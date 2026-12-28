//! Dragging one of several tiles in a window by its tab or its header: to another place
//! among them, or out of the window.
//!
//! Out there it gets a window of its own, where it is let go. Or it goes to the one that
//! is there, if that offers to take it ([`super::docking`]). All of this can be done with
//! the keyboard as well.

use floret_core::groups::GroupLayout;
use floret_core::model::{NoteGeometry, NoteId};
use floret_platform::placement::{self, Placement};
use floret_platform::window_ext::RawWindowHandle;
use gpui_kit::base::GlobalState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, CursorStyle, InteractiveElement as _, IntoElement as _, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Size,
    Styled as _, Subscription, Task, Window, div, point, px,
};

use super::TileView;
use super::docking::{CHECK_INTERVAL, Dwell, follow, has_offer, take_offer};
use crate::actions::{MoveTileBackward, MoveTileForward};
use crate::assets::Lucide;
use crate::text::AppText;
use crate::theme::{NotePalette, scaled_px};
use crate::views::pointer_drag::{DRAG_DISTANCE, on_escape, pointer_listeners};
use crate::views::tile_placement::tile_handle;
use crate::views::widgets::action_pill;
use crate::views::{TITLE_BAR_HEIGHT_AT_100, TITLE_BAR_START_PADDING};

/// How far out of the window a tile is dragged until it is meant to leave it. Along the
/// tabs, the pointer easily gets over the edge.
const TEAR_OFF_DISTANCE: Pixels = px(24.);
/// How far right in the title of its new window the pointer has a tile. At 100 % UI scale.
const GRIP: f32 = 24.;
/// How far off a window may be from where it was let go. In logical pixels.
const PLACE_TOLERANCE: f64 = 16.;

/// A tab or a header that the mouse button is held on.
pub(super) struct TileDrag {
    note: NoteId,
    pressed_at: Point<Pixels>,
    /// `None` as long as this can still become a click.
    over: Option<DragOver>,
    /// Gets Escape before anything else.
    escape: Option<Subscription>,
    /// Lets other windows offer to take the tile.
    follow: Option<Task<()>>,
}

/// Where a tile is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragOver {
    /// Its own window. It goes before the tile with this index, or after the last one.
    Window(usize),
    /// Anything else.
    Desktop,
}

/// Whether the pointer at `position` has gone far enough out of a window of this `size`.
fn is_torn_off(position: Point<Pixels>, size: Size<Pixels>) -> bool {
    let is_far = |at: Pixels, length: Pixels| {
        !(-TEAR_OFF_DISTANCE..=length + TEAR_OFF_DISTANCE).contains(&at)
    };
    is_far(position.x, size.width) || is_far(position.y, size.height)
}

/// The place that a tile gets if it goes from the one with the index `from` to before the
/// tile that is at `gap` until then.
fn place_after_move(from: usize, gap: usize) -> usize {
    if gap > from { gap - 1 } else { gap }
}

impl TileView {
    /// The mouse button is down on the tab or the header of `note`.
    pub(super) fn on_tile_pressed(
        &mut self,
        note: NoteId,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        // Or the way of the pointer over the notes would select their text.
        GlobalState::suppress_text_selection(cx);
        self.drag = Some(TileDrag {
            note,
            pressed_at: event.position,
            over: None,
            escape: None,
            follow: None,
        });
    }

    fn on_pointer_moved(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(drag), Some(layout)) = (&self.drag, self.contents.layout) else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            // It was released where nobody could tell us.
            self.cancel_drag(cx);
            return;
        }
        if drag.over.is_none() {
            if (event.position - drag.pressed_at).magnitude() < DRAG_DISTANCE {
                return;
            }
            self.begin_drag(window, cx);
        }
        let over = if is_torn_off(event.position, window.viewport_size()) {
            DragOver::Desktop
        } else {
            DragOver::Window(self.gap_at(event.position, layout))
        };
        if let Some(drag) = &mut self.drag
            && drag.over != Some(over)
        {
            drag.over = Some(over);
            cx.notify();
        }
    }

    fn begin_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let docks = self.capabilities.placement && self.app.read(cx).config().tile_docking;
        let Some(drag) = &mut self.drag else {
            return;
        };
        drag.escape = Some(on_escape(Self::cancel_drag, cx));
        if docks {
            let note = drag.note;
            drag.follow = Some(cx.spawn_in(window, async move |this, cx| {
                follow(&[note], note, Dwell::default(), cx, |cx| {
                    let over = this.read_with(cx, |this, _| this.drag.as_ref()?.over);
                    let is_outside = over.ok()?? == DragOver::Desktop;
                    Some(is_outside && !placement::user_input().place_freely)
                })
                .await;
            }));
        }
    }

    fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        self.forget_drag(cx);
        cx.notify();
    }

    /// Nothing comes of what is dragged in this window, if there is something.
    pub(super) fn forget_drag(&mut self, cx: &mut App) {
        if self.drag.take().is_some() {
            take_offer(cx);
        }
    }

    fn on_released(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(TileDrag {
            note,
            over: Some(over),
            ..
        }) = self.drag.take()
        else {
            return;
        };
        cx.notify();
        let offer = take_offer(cx);
        match over {
            DragOver::Window(gap) => self.move_to_gap(note, gap, window, cx),
            DragOver::Desktop => {
                // What is stored and what they have written, before the tile is gone.
                self.save_before_close(window, cx);
                match offer {
                    Some(offer) => offer.accept(cx),
                    None => self.tear_off(note, event.position, window, cx),
                }
            }
        }
    }

    // ----- To another place in the window -------------------------------------

    fn move_to_gap(
        &mut self,
        note: NoteId,
        gap: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(from) = self.index_of(note) {
            self.move_tile(note, place_after_move(from, gap), window, cx);
        }
    }

    fn index_of(&self, note: NoteId) -> Option<usize> {
        self.contents.notes.iter().position(|id| *id == note)
    }

    fn move_tile(&mut self, note: NoteId, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.index_of(note) == Some(to) {
            return;
        }
        // The window gets the size that is stored.
        self.save_bounds(window, cx);
        self.app.update(cx, |state, cx| {
            state.rearrange_tile_group(note, |group| group.move_member(note, to), cx);
        });
    }

    /// Moves the tile in front by `step` places, unless it is the first or the last one
    /// already.
    fn move_front(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let to = self
            .index_of(self.note_id)
            .and_then(|from| from.checked_add_signed(step))
            .filter(|to| *to < self.contents.notes.len());
        if let Some(to) = to {
            self.move_tile(self.note_id, to, window, cx);
        }
    }

    pub(super) fn on_move_backward(
        &mut self,
        _: &MoveTileBackward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_front(-1, window, cx);
    }

    pub(super) fn on_move_forward(
        &mut self,
        _: &MoveTileForward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_front(1, window, cx);
    }

    // ----- To a window of its own -----------------------------------------------

    /// Gives `note` a window of its own, with its title at `position`, seen from this one.
    fn tear_off(
        &mut self,
        note: NoteId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.app.read(cx);
        let geometry = state.note(note).map(|note| note.geometry.sanitized());
        let Some(geometry) = geometry.filter(|_| self.capabilities.placement) else {
            // The system decides where it goes.
            self.app
                .update(cx, |state, cx| state.detach_tile(note, None, cx));
            return;
        };
        let scale = state.config().ui_scale;
        let grip = point(
            px(TITLE_BAR_START_PADDING) + scaled_px(GRIP, scale),
            scaled_px(TITLE_BAR_HEIGHT_AT_100 / 2., scale),
        );
        let origin = window.window_bounds().get_bounds().origin + position - grip;
        let place = NoteGeometry {
            x: origin.x.into(),
            y: origin.y.into(),
            ..geometry
        };
        self.app
            .update(cx, |state, cx| state.detach_tile(note, Some(place), cx));
        hold_under_pointer(note, grip, window, cx);
    }

    // ----- Rendering --------------------------------------------------------------

    /// Whether `note` is dragged right now.
    pub(super) fn is_dragged(&self, note: NoteId) -> bool {
        let drag = self.drag.as_ref();
        drag.is_some_and(|drag| drag.note == note && drag.over.is_some())
    }

    /// Follows the pointer, and shows what letting go of a tile would do in this window. To
    /// be drawn over the tiles.
    pub(super) fn render_drag(
        &self,
        layout: GroupLayout,
        palette: &NotePalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drag = self.drag.as_ref();
        let over = drag.and_then(|drag| Some((self.index_of(drag.note)?, drag.over?)));
        let mark = match over {
            Some((from, DragOver::Window(gap))) if place_after_move(from, gap) != from => {
                self.render_gap(gap, layout, palette)
            }
            // Another window may be about to take it, which shows that itself.
            Some((_, DragOver::Desktop)) if !has_offer(cx) => {
                let icon = Lucide::SquareArrowOutUpRight;
                let label = action_pill(icon, AppText::DetachTile, palette, cx);
                let label = label.debug_selector(|| "tear-off".into());
                let middle = div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center();
                Some(middle.child(label))
            }
            _ => None,
        };
        div()
            .absolute()
            .inset_0()
            .when(over.is_some(), |this| this.cursor(CursorStyle::ClosedHand))
            .child(pointer_listeners(
                Self::on_pointer_moved,
                Self::on_released,
                cx,
            ))
            .children(mark)
            .into_any_element()
    }
}

/// Puts the new window of `note` where the pointer is, with that at `grip` in it, if it is
/// somewhere else. GPUI has places in the pixels of the screen that they are on, and those of
/// another screen can be of another size.
fn hold_under_pointer(note: NoteId, grip: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let Ok(pointer) = placement::pointer() else {
        return;
    };
    window
        .spawn(cx, async move |cx| {
            // Twice, because the window changes its size if it gets to such a screen.
            for _ in 0..2 {
                // It opens after this update, and is told of its new screen after the move.
                cx.background_executor().timer(CHECK_INTERVAL).await;
                let Ok(Some(tile)) = cx.update(|_, cx| tile_handle(note, cx)) else {
                    return;
                };
                // SAFETY: GPUI destroys windows only on this thread, inside updates, and
                // nothing runs between taking the handle above and this call, so the
                // window is still alive.
                if let Err(error) = unsafe { move_under(tile, pointer, grip) } {
                    tracing::warn!(%error, "could not put the tile under the pointer");
                    return;
                }
            }
        })
        .detach();
}

/// Moves `tile` so that `pointer` is at `grip` in it, unless it is about there.
///
/// Must run outside of updates; see [`placement`].
///
/// # Safety
///
/// As for [`placement::placement`].
unsafe fn move_under(
    tile: RawWindowHandle,
    pointer: (f64, f64),
    grip: Point<Pixels>,
) -> floret_platform::Result<()> {
    // SAFETY: forwarded from this function's own contract.
    let place = unsafe { placement::placement(tile) }?;
    let Placement {
        window,
        logical_pixel,
        ..
    } = place;
    let left = pointer.0 - f64::from(grip.x) * logical_pixel;
    let top = pointer.1 - f64::from(grip.y) * logical_pixel;
    let off = (window.left - left).abs().max((window.top - top).abs());
    if off > PLACE_TOLERANCE * logical_pixel {
        // SAFETY: as above.
        unsafe { placement::move_window(tile, (left, top), false) }?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::TextSelection;
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Modifiers, TestAppContext, VisualTestContext, size,
    };

    use super::*;
    use crate::actions::ShowNextTile;
    use crate::test_app::{TestApp, bounds, close, resize, view};
    use crate::views::tile::docking::testing::offer_to_take;
    use crate::views::tile::testing::{act, frame, front, start, windows};

    /// Where the pointer is after it went `right` and `down` from the middle of `selector`.
    fn from_middle_of(
        window: AnyWindowHandle,
        selector: &'static str,
        (right, down): (f32, f32),
        cx: &mut TestAppContext,
    ) -> Point<Pixels> {
        let part = bounds(window, selector, cx).expect("drawn");
        part.center() + point(px(right), px(down))
    }

    /// Presses the button on `selector` and moves the pointer to `to`.
    fn drag(
        window: AnyWindowHandle,
        selector: &'static str,
        to: Point<Pixels>,
        cx: &mut TestAppContext,
    ) {
        let from = from_middle_of(window, selector, (0., 0.), cx);
        let mut window = VisualTestContext::from_window(window, cx);
        window.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        window.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    fn release(window: AnyWindowHandle, at: Point<Pixels>, cx: &mut TestAppContext) {
        VisualTestContext::from_window(window, cx).simulate_mouse_up(
            at,
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.run_until_parked();
    }

    /// The tiles of the only window as they are stored.
    fn stored_order(app: &TestApp) -> Vec<usize> {
        let groups = app.other_process().tile_groups().expect("read");
        let members = groups.iter().next().expect("a group").members();
        let index_of = |id: &NoteId| app.notes.iter().position(|note| note == id);
        members.iter().filter_map(index_of).collect()
    }

    #[test]
    fn a_tile_leaves_its_window_only_well_beyond_the_edge() {
        let is_torn_off =
            |x: f32, y: f32| is_torn_off(point(px(x), px(y)), size(px(300.), px(200.)));
        assert!(!is_torn_off(150., 100.));
        assert!(!is_torn_off(-24., 100.));
        assert!(is_torn_off(-25., 100.));
        assert!(!is_torn_off(324., 224.));
        assert!(is_torn_off(325., 100.));
        assert!(is_torn_off(150., 225.));
        assert!(is_torn_off(150., -25.));
    }

    #[test]
    fn the_gaps_next_to_a_tile_leave_it_where_it_is() {
        let after_move = |from: usize| [0, 1, 2, 3].map(|gap| place_after_move(from, gap));
        assert_eq!(after_move(0), [0, 0, 1, 2]);
        assert_eq!(after_move(1), [0, 1, 1, 2]);
        assert_eq!(after_move(2), [0, 1, 2, 2]);
    }

    #[gpui_kit::test]
    fn tabs_and_cards_change_places(cx: &mut TestAppContext) {
        for (layout, first, last, past_the_middle) in [
            (GroupLayout::Tabs, "tile-tab-0", "tile-tab-2", (3., 0.)),
            (
                GroupLayout::Stack,
                "tile-card-header-0",
                "tile-card-2",
                (0., 3.),
            ),
        ] {
            let (app, window) = start(&["first", "second", "third"], layout, cx);
            let size_before = frame(&app, 0, cx).geometry;
            let to = from_middle_of(window, last, past_the_middle, cx);
            drag(window, first, to, cx);
            assert!(bounds(window, "drop-line", cx).is_some());
            assert_eq!(windows(&app, cx), [[0, 1, 2]], "not before it is let go");
            release(window, to, cx);
            assert_eq!(windows(&app, cx), [[1, 2, 0]]);
            assert_eq!(stored_order(&app), [1, 2, 0]);
            assert_eq!(bounds(window, "drop-line", cx), None);
            assert_eq!(front(&app, window, cx), 0);
            assert_eq!(frame(&app, 0, cx).geometry, size_before);
        }
    }

    #[gpui_kit::test]
    fn a_drag_over_the_notes_selects_no_text(cx: &mut TestAppContext) {
        let text = "some words to select ".repeat(30);
        let (_app, window) = start(&[&text, &text], GroupLayout::Stack, cx);
        let selects = |cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| {
                TextSelection::has_selection(window, cx)
            })
            .expect("open")
        };
        let over_text = from_middle_of(window, "tile-card-body-1", (0., -60.), cx);
        drag(window, "tile-card-body-0", over_text, cx);
        assert!(selects(cx), "from text to text it does");
        release(window, over_text, cx);
        drag(window, "tile-card-header-0", over_text, cx);
        assert!(!selects(cx));
        release(window, over_text, cx);
    }

    #[gpui_kit::test]
    fn a_click_or_a_way_back_moves_nothing(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second"], GroupLayout::Tabs, cx);
        let nearby = from_middle_of(window, "tile-tab-1", (-2., 2.), cx);
        drag(window, "tile-tab-1", nearby, cx);
        let is_dragged = |cx: &mut TestAppContext| {
            view::<TileView>(window, cx).read_with(cx, |tile, _| {
                tile.contents.notes.iter().any(|id| tile.is_dragged(*id))
            })
        };
        assert!(!is_dragged(cx), "this may still be a click");
        release(window, nearby, cx);
        assert_eq!(front(&app, window, cx), 1);

        // Escape leaves everything as it was.
        let first = from_middle_of(window, "tile-tab-0", (-3., 0.), cx);
        drag(window, "tile-tab-1", first, cx);
        assert!(is_dragged(cx));
        cx.simulate_keystrokes(window, "escape");
        assert!(!is_dragged(cx));
        release(window, first, cx);
        // Nor does it move if it is let go where it was.
        let back = from_middle_of(window, "tile-tab-1", (10., 0.), cx);
        drag(window, "tile-tab-1", back, cx);
        assert!(is_dragged(cx));
        assert_eq!(bounds(window, "drop-line", cx), None);
        release(window, back, cx);
        assert_eq!(windows(&app, cx), [[0, 1]]);
    }

    #[gpui_kit::test]
    fn a_tab_let_go_outside_gets_a_window_there(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        let just_outside = point(px(410.), px(50.));
        drag(window, "tile-tab-1", just_outside, cx);
        assert_eq!(bounds(window, "tear-off", cx), None);
        let outside = point(px(700.), px(80.));
        VisualTestContext::from_window(window, cx).simulate_mouse_move(
            outside,
            MouseButton::Left,
            Modifiers::none(),
        );
        assert!(bounds(window, "tear-off", cx).is_some());
        let before = frame(&app, 1, cx).geometry;
        release(window, outside, cx);
        assert_eq!(windows(&app, cx), [vec![0, 2], vec![1]]);
        assert_eq!(bounds(window, "tear-off", cx), None);

        let after = frame(&app, 1, cx).geometry;
        let own = app.state.read_with(cx, |state, _| {
            state.note(app.notes[1]).map(|note| note.geometry)
        });
        assert_eq!(Some(after), own);
        if view::<TileView>(window, cx).read_with(cx, |tile, _| tile.capabilities.placement) {
            // The pointer has it by its title.
            let title = px(before.x) + outside.x - px(after.x);
            assert!(title > px(TITLE_BAR_START_PADDING));
            assert!(title < px(TITLE_BAR_START_PADDING + 60.));
            let title = px(before.y) + outside.y - px(after.y);
            assert!(title > px(0.) && title < px(TITLE_BAR_HEIGHT_AT_100));
        }
    }

    /// The app with two tiles behind tabs in the first window, and one in the second.
    fn start_with_two_windows(cx: &mut TestAppContext) -> (TestApp, [AnyWindowHandle; 2]) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        let third = app.notes[2];
        app.state
            .update(cx, |state, cx| state.detach_tile(third, None, cx));
        cx.run_until_parked();
        let own = app.open_tile(third, cx);
        resize(own, size(px(300.), px(400.)), cx);
        (app, [window, own])
    }

    #[gpui_kit::test]
    fn a_tab_goes_to_the_window_that_offers_to_take_it(cx: &mut TestAppContext) {
        let (app, [window, other]) = start_with_two_windows(cx);
        let (outside, inside) = (point(px(700.), px(80.)), point(px(150.), px(200.)));

        // The one that would take it says so, and not this one.
        drag(window, "tile-tab-0", outside, cx);
        offer_to_take(&app, &[0], 2, inside, cx).expect("an offer");
        assert_eq!(bounds(window, "tear-off", cx), None);
        assert!(bounds(other, "drop-area", cx).is_some());
        cx.simulate_keystrokes(window, "escape");
        cx.run_until_parked();
        assert_eq!(bounds(other, "drop-area", cx), None);
        release(window, outside, cx);
        assert_eq!(windows(&app, cx), [vec![0, 1], vec![2]]);

        drag(window, "tile-tab-0", outside, cx);
        offer_to_take(&app, &[0], 2, inside, cx).expect("an offer");
        release(window, outside, cx);
        assert_eq!(windows(&app, cx), [vec![1], vec![2, 0]]);
        assert_eq!(front(&app, other, cx), 0);
        assert_eq!(cx.update(|cx| cx.active_window()), Some(other));
    }

    #[gpui_kit::test]
    fn an_offer_ends_with_the_window_that_the_drag_began_in(cx: &mut TestAppContext) {
        let (app, [window, other]) = start_with_two_windows(cx);
        drag(window, "tile-tab-0", point(px(700.), px(80.)), cx);
        offer_to_take(&app, &[0], 2, point(px(150.), px(200.)), cx).expect("an offer");
        close(window, cx);
        assert!(!cx.update(|cx| has_offer(cx)));
        assert_eq!(bounds(other, "drop-area", cx), None);
    }

    #[gpui_kit::test]
    fn the_keys_move_the_tile_in_front(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Stack, cx);
        act(window, MoveTileBackward, cx);
        assert_eq!(windows(&app, cx), [[0, 1, 2]], "it is the first one");
        act(window, MoveTileForward, cx);
        assert_eq!(windows(&app, cx), [[1, 0, 2]]);
        act(window, MoveTileForward, cx);
        act(window, MoveTileForward, cx);
        assert_eq!(windows(&app, cx), [[1, 2, 0]]);
        assert_eq!(front(&app, window, cx), 0);
        act(window, ShowNextTile, cx);
        assert_eq!(front(&app, window, cx), 1);
        cx.simulate_keystrokes(window, "ctrl-shift-pagedown");
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [[2, 1, 0]]);
    }
}
