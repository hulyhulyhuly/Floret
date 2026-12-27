//! What the pointer does on the board: it moves what is in sight, cards and frames, gives
//! those another size, selects, and links one card with another.
//!
//! Where something is goes to the disk once, when the button is released. Until then only
//! [`BoardView::moves`](super::BoardView) has it, and Escape takes it back.

use floret_core::boards::{Area, CARD_SIZE, Camera, CardSide, FrameId, MIN_ITEM_SIZE};
use floret_core::model::NoteId;
use gpui_kit::base::GlobalState;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::{
    Context, CursorStyle, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point, ScrollDelta, ScrollEvent,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, point,
};

use super::scene::{Moves, Selection, Target};
use super::spots::CardSpot;
use super::viewport::Viewport;
use super::{BoardView, on_grid, snapped};
use crate::views::dragged_notes::DraggedNotes;
use crate::views::pointer_drag::{DRAG_DISTANCE, on_escape};

/// By how much one notch of the wheel zooms, and how many lines Windows makes of it unless
/// the user wants something else.
const WHEEL_ZOOM: f32 = 1.12;
const LINES_PER_NOTCH: f32 = 3.;
/// How many pixels of a touchpad are as much as a notch.
const PIXELS_PER_NOTCH: f32 = 60.;

/// A mouse button that is held on the board.
pub(super) struct Drag {
    button: MouseButton,
    /// Where it was pressed: in the window, on the board, and on what.
    pressed_at: Point<Pixels>,
    place: (f32, f32),
    target: Target,
    /// What a click there does something with.
    spot: Option<CardSpot>,
    pub action: DragAction,
    /// Whether the pointer has gone far enough for more than a click.
    pub is_under_way: bool,
    /// Gets Escape before anything else.
    escape: Option<Subscription>,
}

/// What comes along with the pointer.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum DragAction {
    Nothing,
    /// What is in sight. This was it.
    Look(Camera),
    /// Cards and frames, which were at these places.
    Move(Moves),
    /// The lower right corner of a card or a frame, which had this area.
    Resize(Area),
    /// The end of a new link. It starts at a side of a card.
    Link {
        from: NoteId,
        side: CardSide,
        to: (f32, f32),
    },
    /// The corner of an area. What is in there is selected, as well as what was before.
    Select {
        before: Selection,
        to: (f32, f32),
    },
}

impl Drag {
    /// The point of the board where the button was pressed.
    pub fn place(&self) -> (f32, f32) {
        self.place
    }
}

impl BoardView {
    /// What is at a point of the board.
    fn target_at(&self, place: (f32, f32)) -> Target {
        self.scene
            .target_at(place, self.dotted(), 1. / self.camera.zoom)
    }

    /// The card with the dots that links are dragged from: the one under the pointer, or
    /// else the one that is selected.
    pub(super) fn dotted(&self) -> Option<NoteId> {
        match (&self.drag, self.hover) {
            (Some(drag), _) if drag.is_under_way => None,
            (_, Target::Card(id) | Target::CardCorner(id) | Target::Dot(id, _)) => Some(id),
            _ => self.single_card(),
        }
    }

    /// The frame with the mark at its corner, by which its size is changed: the one under
    /// the pointer, or else the one that is selected.
    pub(super) fn cornered(&self) -> Option<FrameId> {
        match (self.hover, self.selection.frames.as_slice()) {
            (Target::Frame(id) | Target::FrameCorner(id), _) => Some(id),
            (_, [id]) => Some(*id),
            _ => None,
        }
    }

    // ----- Pressing ------------------------------------------------------------

    fn on_pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Or the way of the pointer over the cards would select their text.
        GlobalState::suppress_text_selection(cx);
        window.focus(&self.focus_handle, cx);
        self.store_moves(cx);
        let place = self.viewport(cx).to_board(event.position);
        let target = self.target_at(place);
        let spot = self.spot_at(target, event.position, cx);
        let used_spot = self.used_spot.take();
        if event.click_count > 1 && used_spot.is_some() && used_spot != spot {
            // The first click has already led somewhere else, which this one does not mean.
            return;
        }
        let adds = event.modifiers.shift || event.modifiers.secondary(cx);
        let action = if event.button == MouseButton::Middle {
            DragAction::Look(self.camera)
        } else if adds {
            self.add_to_selection(target, place, cx)
        } else if event.click_count == 2 && spot.is_none() {
            self.drag = None;
            if target == Target::Board {
                self.new_note(card_around(place), None, cx);
            } else {
                self.open(target, window, cx);
            }
            return;
        } else {
            self.take_hold(target, place, cx)
        };
        self.drag = Some(Drag {
            button: event.button,
            pressed_at: event.position,
            place,
            target,
            spot,
            action,
            is_under_way: false,
            escape: None,
        });
        cx.notify();
    }

    fn add_to_selection(
        &mut self,
        target: Target,
        place: (f32, f32),
        cx: &mut Context<Self>,
    ) -> DragAction {
        if target == Target::Board {
            return DragAction::Select {
                before: self.selection.clone(),
                to: place,
            };
        }
        let mut selection = self.selection.clone();
        selection.toggle(target);
        self.select(selection, cx);
        DragAction::Nothing
    }

    fn take_hold(
        &mut self,
        target: Target,
        place: (f32, f32),
        cx: &mut Context<Self>,
    ) -> DragAction {
        // The board itself may be about to be moved, which leaves the selection alone.
        if target != Target::Board && !self.selection.contains(target) {
            self.select(Selection::of(target), cx);
        }
        match target {
            Target::Board => DragAction::Look(self.camera),
            Target::Card(_) | Target::Frame(_) => {
                let moved = self.scene.moved_with(&self.selection);
                DragAction::Move(self.scene.places_of(&moved))
            }
            Target::CardCorner(_) | Target::FrameCorner(_) => {
                let places = self.scene.places_of(&Selection::of(target));
                let area = places.place_of(target);
                area.map_or(DragAction::Nothing, DragAction::Resize)
            }
            Target::Dot(from, side) => DragAction::Link {
                from,
                side,
                to: place,
            },
            Target::Line(..) => DragAction::Nothing,
        }
    }

    // ----- Moving --------------------------------------------------------------

    /// The pointer has moved, wherever that is, while a button may be held.
    pub(super) fn on_pointer_moved(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        if event.pressed_button != Some(drag.button) {
            // It was released where nobody could tell us.
            self.cancel_drag(cx);
            return;
        }
        if !drag.is_under_way {
            if (event.position - drag.pressed_at).magnitude() < DRAG_DISTANCE {
                return;
            }
            drag.is_under_way = true;
            drag.escape = Some(on_escape(Self::cancel_drag, cx));
        }
        self.follow(event.position, event.modifiers.alt, cx);
    }

    /// Takes along what is dragged. `is_free` lets it go between the points of the grid.
    fn follow(&mut self, position: Point<Pixels>, is_free: bool, cx: &mut Context<Self>) {
        let viewport = self.viewport(cx);
        let to = viewport.to_board(position);
        let Some(drag) = &mut self.drag else {
            return;
        };
        let offset = (to.0 - drag.place.0, to.1 - drag.place.1);
        match &mut drag.action {
            DragAction::Nothing => {}
            DragAction::Look(camera) => {
                let before = Viewport {
                    camera: *camera,
                    ..viewport
                };
                let camera = before.dragged(position - drag.pressed_at);
                self.look_at(camera, cx);
            }
            DragAction::Move(places) => {
                let Some(held) = places.place_of(drag.target) else {
                    return;
                };
                // All of them go as far as the one that the pointer is on.
                let offset = (
                    snapped(held.x + offset.0, is_free) - held.x,
                    snapped(held.y + offset.1, is_free) - held.y,
                );
                self.moves = places.clone().moved_by(offset);
                self.refresh(cx);
            }
            DragAction::Resize(area) => {
                self.moves = Moves::of(drag.target, resized(*area, offset, is_free));
                self.refresh(cx);
            }
            DragAction::Link { to: end, .. } => {
                *end = to;
                cx.notify();
            }
            DragAction::Select { before, to: end } => {
                *end = to;
                let mut selection = before.clone();
                selection.extend(self.scene.inside(Area::between(drag.place, to)));
                self.selection = selection;
                self.refresh(cx);
            }
        }
    }

    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        match drag.action {
            DragAction::Look(camera) => self.look_at(camera, cx),
            DragAction::Select { before, .. } => self.selection = before,
            _ => {}
        }
        self.moves = Moves::default();
        self.refresh(cx);
    }

    // ----- Letting go ----------------------------------------------------------

    /// A button has been released, wherever that is.
    pub(super) fn on_released(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .drag
            .as_ref()
            .is_none_or(|drag| drag.button != event.button)
        {
            return;
        }
        let Some(drag) = self.drag.take() else {
            return;
        };
        cx.notify();
        if !drag.is_under_way {
            let is_click = drag.button == MouseButton::Left && drag.action != DragAction::Nothing;
            if is_click {
                // Also if it was one of several that are selected.
                self.select(Selection::of(drag.target), cx);
                if let Some(spot) = drag.spot {
                    self.use_spot(spot, window, cx);
                }
            }
            return;
        }
        match drag.action {
            DragAction::Move(_) => self.store_moves(cx),
            DragAction::Resize(_) => self.store_size(cx),
            DragAction::Link { from, side, to } => self.finish_link(from, side, to, cx),
            DragAction::Select { .. } => self.tell_active_note(cx),
            DragAction::Nothing | DragAction::Look(_) => {}
        }
    }

    /// Links `from` with the card at `to`, or with a new note if there is none.
    fn finish_link(
        &mut self,
        from: NoteId,
        side: CardSide,
        to: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        match self.scene.card_at(to) {
            Some(note) if note == from => {}
            Some(note) => self.link(from, note, cx),
            None => self.new_note(card_at_end(side, to), Some(from), cx),
        }
    }

    // ----- Everything else that the pointer does -------------------------------

    fn on_hovered(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.look_under(event.position, cx);
    }

    /// Finds out what the pointer is on now.
    fn look_under(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.drag.is_none() {
            let place = self.viewport(cx).to_board(position);
            let target = self.target_at(place);
            let spot = self.spot_at(target, position, cx);
            self.set_hover(target, spot, cx);
        }
    }

    fn set_hover(&mut self, target: Target, spot: Option<CardSpot>, cx: &mut Context<Self>) {
        if self.hover != target || self.hovered_spot != spot {
            self.hover = target;
            self.hovered_spot = spot;
            cx.notify();
        }
    }

    /// The right button. The menu itself opens after that.
    fn on_menu_pressed(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        GlobalState::suppress_text_selection(cx);
        window.focus(&self.focus_handle, cx);
        self.cancel_drag(cx);
        let place = self.viewport(cx).to_board(event.position);
        let target = self.target_at(place);
        if !self.selection.contains(target) {
            self.select(Selection::of(target), cx);
        }
        self.menu_target = (target, place);
    }

    fn on_scrolled(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if event.modifiers.secondary(cx) {
            let notches = match event.delta {
                ScrollDelta::Lines(lines) => lines.y / LINES_PER_NOTCH,
                ScrollDelta::Pixels(offset) => offset.y.as_f32() / PIXELS_PER_NOTCH,
            };
            self.zoom_to(self.zoom * WHEEL_ZOOM.powf(notches), event.position, cx);
        } else {
            let mut offset = event.delta.pixel_delta(window.line_height());
            // Some systems do this by themselves.
            if event.modifiers.shift && offset.x.as_f32() == 0. {
                offset = point(offset.y, offset.x);
            }
            self.look_at(self.viewport(cx).dragged(offset), cx);
        }
        self.go_on_from(event.position, event.modifiers.alt, cx);
    }

    fn on_pinched(&mut self, event: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.zoom_to(self.zoom * (1. + event.delta), event.position, cx);
        self.go_on_from(event.position, event.modifiers.alt, cx);
    }

    /// The board has moved under the pointer. What is dragged stays with that.
    fn go_on_from(&mut self, position: Point<Pixels>, is_free: bool, cx: &mut Context<Self>) {
        let camera = self.camera;
        match &mut self.drag {
            Some(drag) => {
                if let DragAction::Look(before) = &mut drag.action {
                    *before = camera;
                    drag.pressed_at = position;
                } else if drag.is_under_way {
                    self.follow(position, is_free, cx);
                }
            }
            None => self.look_under(position, cx),
        }
    }

    fn on_notes_dropped(
        &mut self,
        dragged: &DraggedNotes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self.viewport(cx).to_board(window.mouse_position());
        window.focus(&self.focus_handle, cx);
        match dragged.ids[..] {
            [note] => self.put_note(note, card_around(place), cx),
            _ => self.add_notes_near(&dragged.ids, place, cx),
        }
    }

    fn cursor(&self) -> CursorStyle {
        let target = match &self.drag {
            Some(drag) if drag.is_under_way => match drag.action {
                DragAction::Look(_) | DragAction::Move(_) => return CursorStyle::ClosedHand,
                DragAction::Select { .. } => return CursorStyle::Crosshair,
                _ => drag.target,
            },
            Some(Drag { spot: Some(_), .. }) => return CursorStyle::PointingHand,
            Some(drag) => drag.target,
            None if self.hovered_spot.is_some() => return CursorStyle::PointingHand,
            None => self.hover,
        };
        match target {
            Target::Dot(..) => CursorStyle::Crosshair,
            Target::CardCorner(_) | Target::FrameCorner(_) => CursorStyle::ResizeUpLeftDownRight,
            Target::Line(..) => CursorStyle::PointingHand,
            Target::Card(_) | Target::Frame(_) => CursorStyle::OpenHand,
            Target::Board => CursorStyle::Arrow,
        }
    }

    /// What hears of the pointer, for all that is drawn below it.
    pub(super) fn render_surface(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        div()
            .id("board-surface")
            .debug_selector(|| "board".into())
            .absolute()
            .inset_0()
            .occlude()
            .cursor(self.cursor())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_pressed))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_pressed))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_menu_pressed))
            // The left one is followed out of the window; see `render_ground`.
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_released))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::on_released))
            .on_mouse_move(cx.listener(Self::on_hovered))
            .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
                if !is_over && this.drag.is_none() {
                    this.set_hover(Target::Board, None, cx);
                }
            }))
            .on_scroll(cx.listener(Self::on_scrolled))
            .on_pinch(cx.listener(Self::on_pinched))
            .drag_over::<DraggedNotes>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(Self::on_notes_dropped))
            .on_drop(cx.listener(Self::on_files_dropped))
            .context_menu(move |menu, window, cx| match view.upgrade() {
                Some(view) => super::menus::board_menu(menu, &view, window, cx),
                None => menu,
            })
    }
}

/// `area` with its lower right corner `offset` further.
fn resized(area: Area, offset: (f32, f32), is_free: bool) -> Area {
    let right = snapped(area.right() + offset.0, is_free);
    let bottom = snapped(area.bottom() + offset.1, is_free);
    Area {
        width: (right - area.x).max(MIN_ITEM_SIZE.0),
        height: (bottom - area.y).max(MIN_ITEM_SIZE.1),
        ..area
    }
}

/// A new card with its middle at `place`.
pub(super) fn card_around((x, y): (f32, f32)) -> Area {
    let (width, height) = CARD_SIZE;
    on_grid(Area::new(x - width / 2., y - height / 2., width, height))
}

/// A new card at the end of a line that starts at `side` of another one.
fn card_at_end(side: CardSide, (x, y): (f32, f32)) -> Area {
    let (width, height) = CARD_SIZE;
    let (left, top) = match side {
        CardSide::Top => (x - width / 2., y - height),
        CardSide::Right => (x, y - height / 2.),
        CardSide::Bottom => (x - width / 2., y),
        CardSide::Left => (x - width, y - height / 2.),
    };
    on_grid(Area::new(left, top, width, height))
}
