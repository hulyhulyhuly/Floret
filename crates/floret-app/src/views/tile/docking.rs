//! Dragging tiles together: a tile that is let go over the window of another one shares
//! that from then on. An experiment, off by default
//! ([`AppConfig::tile_docking`](floret_core::config::AppConfig::tile_docking)).
//!
//! What is dragged is a window with everything in it ([`dock_after_drag`]) or one of
//! several tiles in a window ([`super::tab_drag`]). The window under the pointer offers to
//! take it ([`Offer`]) and shows what it would do with it. Where in that window the pointer
//! is decides how they share it ([`DropPlace`]).
//!
//! Tiles are moved across others all the time, and stand partly over them. So a window
//! makes no offer before the pointer has rested there for a moment, and none if the drag
//! began over it.
//!
//! While the system moves a window, GPUI tells nothing about the pointer. This works
//! through [`floret_platform::placement`], and only on Windows and macOS.

use std::time::Duration;

use floret_core::groups::{GroupLayout, MAX_GROUP_MEMBERS, Side};
use floret_core::model::NoteId;
use floret_platform::placement::{self, Placement};
use floret_platform::window_ext::{self, RawWindowHandle};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, AsyncWindowContext, Bounds, Context, Div, Entity, Global,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels, Point, ScrollHandle,
    Styled as _, Window, div, point, px, relative, size,
};

use super::{TileView, tile_view};
use crate::assets::Lucide;
use crate::state::FloretAppGlobal;
use crate::text::AppText;
use crate::theme::{NotePalette, scaled_px};
use crate::views::TITLE_BAR_HEIGHT_AT_100;
use crate::views::tile_placement::{is_moved, other_tiles};
use crate::views::widgets::action_pill;

/// How long the pointer rests over a window until that makes an offer. Crossing it takes
/// less.
const DWELL_TIME: Duration = Duration::from_millis(180);
/// How often to look what is under the pointer.
pub(super) const CHECK_INTERVAL: Duration = Duration::from_millis(30);
/// How much a window hides of the one that would take it.
const DRAGGED_OPACITY: f32 = 0.45;
/// The line that shows where among others a tile would go.
const LINE_WIDTH: Pixels = px(3.);

// ----- Offers ---------------------------------------------------------------

/// Where a tile goes in the window of others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DropPlace {
    /// Before the tile with this index, or after the last one.
    index: usize,
    /// How they share the window then.
    layout: GroupLayout,
}

impl DropPlace {
    /// At the height `y` of a window with one tile: its title and the middle put the two
    /// behind tabs, and the ends of the text put them below each other.
    fn next_to_one(y: Pixels, title_bottom: Pixels, window_bottom: Pixels) -> Self {
        let quarter = (window_bottom - title_bottom) / 4.;
        let is_above = (title_bottom..title_bottom + quarter).contains(&y);
        let is_below = y >= window_bottom - quarter;
        Self {
            index: if is_above { 0 } else { 1 },
            layout: if is_above || is_below {
                GroupLayout::Stack
            } else {
                GroupLayout::Tabs
            },
        }
    }
}

/// What the window under the pointer would do if what is dragged was let go now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Offer {
    /// The tiles that are dragged.
    guests: Vec<NoteId>,
    /// The one of them that comes to the front.
    front: NoteId,
    /// The tile that is in front in the window that would take them.
    host: NoteId,
    place: DropPlace,
}

impl Offer {
    /// That of the window of `host`, with the pointer at `position` in it, if there is
    /// room for the `guests`.
    fn of(
        host: NoteId,
        position: Point<Pixels>,
        guests: &[NoteId],
        front: NoteId,
        cx: &mut App,
    ) -> Option<Self> {
        let state = FloretAppGlobal::state(cx).read(cx);
        if state.tile_members(host).len() + guests.len() > MAX_GROUP_MEMBERS {
            return None;
        }
        let place = with_tile(host, cx, |tile, window, cx| {
            tile.drop_place(position, window, cx)
        })?;
        Some(Self {
            guests: guests.to_vec(),
            front,
            host,
            place,
        })
    }

    /// Lets the window have what is dragged.
    ///
    /// Not from an update of that window.
    pub(super) fn accept(self, cx: &mut App) {
        let host = self.host;
        with_tile(host, cx, |tile, window, cx| {
            tile.take_in(&self, window, cx);
        });
    }
}

/// Calls `act` with the window that shows the tile of `id`, if there is one.
fn with_tile<R>(
    id: NoteId,
    cx: &mut App,
    act: impl FnOnce(&mut TileView, &mut Window, &mut Context<TileView>) -> R,
) -> Option<R> {
    let state = FloretAppGlobal::state(cx).read(cx);
    let window = *state.windows.tile_windows.get(&id)?;
    let result = window.update(cx, |root, window, cx| {
        let tile = tile_view(root, cx)?;
        Some(tile.update(cx, |tile, cx| act(tile, window, cx)))
    });
    result.ok()?
}

/// What the windows of tiles have to know about each other during a drag.
///
/// Not a part of [`AppState`](crate::state::AppState): it changes with the pointer, and
/// only tiles are to be drawn again for that.
#[derive(Default)]
pub(super) struct TileDocking {
    offer: Option<Offer>,
}

struct TileDockingGlobal(Entity<TileDocking>);

impl Global for TileDockingGlobal {}

impl TileDocking {
    /// The one that all tiles share.
    pub(super) fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(docking) = cx.try_global::<TileDockingGlobal>() {
            return docking.0.clone();
        }
        let docking = cx.new(|_| Self::default());
        cx.set_global(TileDockingGlobal(docking.clone()));
        docking
    }

    fn get(cx: &App) -> Option<&Offer> {
        let docking = cx.try_global::<TileDockingGlobal>()?;
        docking.0.read(cx).offer.as_ref()
    }

    fn set(&mut self, offer: Option<Offer>, cx: &mut Context<Self>) {
        if self.offer != offer {
            self.offer = offer;
            cx.notify();
        }
    }

    /// The offer there is, which ends with this.
    fn take(&mut self, cx: &mut Context<Self>) -> Option<Offer> {
        let offer = self.offer.take();
        if offer.is_some() {
            cx.notify();
        }
        offer
    }
}

// ----- Following a drag -----------------------------------------------------

/// Tells the window that the pointer rests on from those that it crosses.
#[derive(Default)]
pub(super) struct Dwell {
    /// The one that the drag began over. It does not count before the pointer has been
    /// somewhere else.
    ignored: Option<NoteId>,
    /// The one under the pointer, and how often in a row it was.
    over: Option<(NoteId, u32)>,
}

impl Dwell {
    /// `tile` is what is under the pointer now, a [`CHECK_INTERVAL`] after the last call.
    /// Tells whether it has been that for long enough.
    fn rests_on(&mut self, tile: Option<NoteId>) -> bool {
        if self.ignored != tile {
            self.ignored = None;
        }
        let counted = tile.filter(|_| self.ignored.is_none());
        match &mut self.over {
            Some((over, checks)) if counted == Some(*over) => *checks += 1,
            over => *over = counted.map(|tile| (tile, 1)),
        }
        self.over
            .is_some_and(|(_, checks)| CHECK_INTERVAL * checks >= DWELL_TIME)
    }
}

/// Lets the user put the window of the tile of `id`, which is `window`, onto another one.
///
/// To be called when they press the mouse button on it, which is how a drag begins. If
/// Windows is set to show just the outline of a window that is dragged, it does not move
/// before it is let go, and nothing happens here.
pub(super) fn dock_after_drag(id: NoteId, window: &mut Window, cx: &mut App) {
    if !FloretAppGlobal::state(cx).read(cx).config().tile_docking {
        return;
    }
    let before = window.bounds();
    window
        .spawn(cx, async move |cx| {
            let began_over = tile_at_pointer(id, cx).unwrap_or_default();
            let dwell = Dwell {
                ignored: began_over.map(|(tile, _)| tile),
                over: None,
            };
            if !begins_to_move(before, cx).await {
                return;
            }
            let dragged = cx.update(|_, cx| {
                let docking = TileDocking::shared(cx);
                let state = FloretAppGlobal::state(cx).read(cx);
                let guests = state.tile_members(id).to_vec();
                (docking, guests, state.front_of(id))
            });
            let Ok((docking, guests, front)) = dragged else {
                return;
            };
            follow(&guests, front, dwell, cx, |cx| {
                let input = placement::user_input();
                let is_moved = cx.update(|window, _| is_moved(before, window)).ok()?;
                input.button.then_some(is_moved && !input.place_freely)
            })
            .await;
            // It is closed below, but not while the system still moves it.
            while placement::user_input().in_move_loop {
                cx.background_executor().timer(CHECK_INTERVAL).await;
            }
            if let Some(offer) = docking.update(cx, TileDocking::take) {
                // Fails if it has been closed during the drag. Then nobody takes it.
                cx.update(|_, cx| offer.accept(cx)).ok();
            }
        })
        .detach();
}

/// Waits until the window of `cx`, which was at `before`, is moved. Returns `false` if the
/// button is released before that.
///
/// What was pressed may be something in the window, such as a tab. If that is dragged,
/// other windows make offers for it, and only [`super::tab_drag`] may touch those.
async fn begins_to_move(before: Bounds<Pixels>, cx: &mut AsyncWindowContext) -> bool {
    loop {
        cx.background_executor().timer(CHECK_INTERVAL).await;
        match cx.update(|window, _| is_moved(before, window)) {
            Ok(false) if placement::user_input().button => {}
            is_moved => return is_moved.unwrap_or(false),
        }
    }
}

/// Lets the windows that the pointer rests on offer to take the `guests`, for as long as
/// those are dragged. `is_open` tells whether they can go to another window right now, and
/// `None` once they have been let go.
pub(super) async fn follow(
    guests: &[NoteId],
    front: NoteId,
    mut dwell: Dwell,
    cx: &mut AsyncWindowContext,
    is_open: impl Fn(&mut AsyncWindowContext) -> Option<bool>,
) {
    loop {
        cx.background_executor().timer(CHECK_INTERVAL).await;
        let Some(is_open) = is_open(cx) else {
            return;
        };
        let tile = if is_open {
            match tile_at_pointer(front, cx) {
                Ok(tile) => tile,
                Err(error) => {
                    tracing::warn!(%error, "cannot tell which tile the pointer is on");
                    cx.update(|_, cx| take_offer(cx)).ok();
                    return;
                }
            }
        } else {
            None
        };
        let rests = dwell.rests_on(tile.map(|(host, _)| host));
        cx.update(|_, cx| {
            let tile = tile.filter(|_| rests);
            let offer = tile.and_then(|(host, at)| Offer::of(host, at, guests, front, cx));
            TileDocking::shared(cx).update(cx, |docking, cx| docking.set(offer, cx));
        })
        .ok();
    }
}

/// Whether a window offers to take what is dragged.
pub(super) fn has_offer(cx: &App) -> bool {
    TileDocking::get(cx).is_some()
}

/// The offer that stands when something is let go. It ends with this.
pub(super) fn take_offer(cx: &mut App) -> Option<Offer> {
    TileDocking::shared(cx).update(cx, TileDocking::take)
}

/// The tile in front in the window under the pointer, other than that of `dragged`, which
/// is the one of `cx`, and where in that window the pointer is.
///
/// Must run outside of updates; see [`placement`].
fn tile_at_pointer(
    dragged: NoteId,
    cx: &mut AsyncWindowContext,
) -> floret_platform::Result<Option<(NoteId, Point<Pixels>)>> {
    let windows = cx.update(|window, cx| {
        let own = window_ext::raw_handle(window).ok()?;
        Some((own, other_tiles(dragged, cx)))
    });
    let Ok(Some((own, tiles))) = windows else {
        return Ok(None);
    };
    let others: Vec<_> = tiles.iter().map(|(_, window)| *window).collect();
    // SAFETY: GPUI destroys windows only on this thread, inside updates, and nothing runs
    // between taking the handles above and this call, so the windows are still alive.
    let found = unsafe { pointer_behind(own, &others) }?;
    Ok(found.map(|(index, position)| (tiles[index].0, position)))
}

/// Which of `windows` the pointer is on, if `dragged` were not there, and where in that
/// window it is.
///
/// Must run outside of updates; see [`placement`].
///
/// # Safety
///
/// As for [`placement::placement`], for all of the windows.
unsafe fn pointer_behind(
    dragged: RawWindowHandle,
    windows: &[RawWindowHandle],
) -> floret_platform::Result<Option<(usize, Point<Pixels>)>> {
    let pointer = placement::pointer()?;
    // SAFETY: forwarded from this function's own contract.
    let Some(index) = (unsafe { placement::window_behind(dragged, pointer, windows) })? else {
        return Ok(None);
    };
    // SAFETY: as above.
    let place = unsafe { placement::placement(windows[index]) }?;
    let Placement {
        window,
        logical_pixel,
        ..
    } = place;
    let inside = |at: f64, from: f64| px(((at - from) / logical_pixel) as f32);
    let position = point(
        inside(pointer.0, window.left),
        inside(pointer.1, window.top),
    );
    Ok(Some((index, position)))
}

// ----- In the window of a tile ----------------------------------------------

/// The index of the gap between `parts` that is closest to `at`: that of the part after it.
fn gap_at(parts: &[Bounds<Pixels>], at: Point<Pixels>, layout: GroupLayout) -> usize {
    let is_before = |part: &&Bounds<Pixels>| match layout {
        GroupLayout::Tabs => part.center().x < at.x,
        GroupLayout::Stack => part.center().y < at.y,
    };
    parts.iter().filter(is_before).count()
}

/// A line in the gap before the part with this `index`, or after the last one, and in any
/// case inside of `visible`.
fn gap_line(
    parts: &[Bounds<Pixels>],
    index: usize,
    layout: GroupLayout,
    visible: Bounds<Pixels>,
) -> Option<Bounds<Pixels>> {
    let (part, is_after) = match parts.get(index) {
        Some(part) => (part, false),
        None => (parts.last()?, true),
    };
    let last = visible.bottom_right() - point(LINE_WIDTH, LINE_WIDTH);
    Some(match layout {
        GroupLayout::Tabs => {
            let x = if is_after { part.right() } else { part.left() };
            let x = x.min(last.x).max(visible.left());
            Bounds::new(
                point(x, visible.top()),
                size(LINE_WIDTH, visible.size.height),
            )
        }
        GroupLayout::Stack => {
            let y = if is_after { part.bottom() } else { part.top() };
            let y = y.min(last.y).max(visible.top());
            Bounds::new(
                point(visible.left(), y),
                size(visible.size.width, LINE_WIDTH),
            )
        }
    })
}

impl TileView {
    /// Whether this window is dragged, over one that would take it.
    pub(super) fn is_offered(&self, cx: &App) -> bool {
        TileDocking::get(cx).is_some_and(|offer| offer.guests == self.contents.notes)
    }

    /// Lets through what is behind the window while that offers to take it.
    pub(super) fn dragged_opacity(&self, cx: &App) -> f32 {
        if self.is_offered(cx) {
            DRAGGED_OPACITY
        } else {
            1.
        }
    }

    /// Where a tile goes that is let go at `position` in this window.
    fn drop_place(&self, position: Point<Pixels>, window: &Window, cx: &App) -> DropPlace {
        let after_front = |layout| {
            let mut notes = self.contents.notes.iter();
            let front = notes.position(|id| *id == self.note_id);
            DropPlace {
                index: front.map_or(0, |front| front + 1),
                layout,
            }
        };
        let is_shaded = self.is_shaded(cx);
        match self.contents.layout {
            None if is_shaded => after_front(GroupLayout::Tabs),
            None => {
                let scale = self.app.read(cx).config().ui_scale;
                let title_bottom = scaled_px(TITLE_BAR_HEIGHT_AT_100, scale);
                DropPlace::next_to_one(position.y, title_bottom, window.viewport_size().height)
            }
            Some(layout) if is_shaded => after_front(layout),
            Some(GroupLayout::Tabs) if position.y > self.tabs_scroll.bounds().bottom() => {
                after_front(GroupLayout::Tabs)
            }
            Some(layout) => DropPlace {
                index: self.gap_at(position, layout),
                layout,
            },
        }
    }

    /// Before which tile one goes that is let go at `position`, among the tabs or cards.
    pub(super) fn gap_at(&self, position: Point<Pixels>, layout: GroupLayout) -> usize {
        gap_at(&self.parts(layout), position, layout)
    }

    /// Where the tabs or the cards are, as they were drawn last.
    fn parts(&self, layout: GroupLayout) -> Vec<Bounds<Pixels>> {
        let scroll = self.parts_scroll(layout);
        let scrolled = scroll.offset();
        (0..self.contents.notes.len())
            .filter_map(|index| Some(scroll.bounds_for_item(index)? + scrolled))
            .collect()
    }

    fn parts_scroll(&self, layout: GroupLayout) -> &ScrollHandle {
        match layout {
            GroupLayout::Tabs => &self.tabs_scroll,
            GroupLayout::Stack => &self.stack_scroll,
        }
    }

    /// Shares this window with what has been let go over it.
    fn take_in(&mut self, offer: &Offer, window: &mut Window, cx: &mut Context<Self>) {
        self.save_bounds(window, cx);
        let is_in = self.app.update(cx, |state, cx| {
            let members = state.tile_members(offer.host);
            let (next_to, side) = match members.get(offer.place.index) {
                Some(next) => (*next, Side::Before),
                None => (members.last().copied().unwrap_or(offer.host), Side::After),
            };
            let layout = Some(offer.place.layout);
            state.join_tiles(next_to, &offer.guests, layout, side, offer.front, cx)
        });
        if is_in {
            // The one that was dragged had the focus.
            window.activate_window();
        }
    }

    /// Drawn over the window while it offers to take what is dragged.
    pub(super) fn render_offer(&self, palette: &NotePalette, cx: &App) -> Option<AnyElement> {
        let offer = TileDocking::get(cx)?;
        if !self.contents.notes.contains(&offer.host) {
            return None;
        }
        let DropPlace { index, layout } = offer.place;
        let marked = |label: Div| {
            div()
                .debug_selector(|| "drop-area".into())
                .flex()
                .items_center()
                .justify_center()
                .bg(palette.accent.opacity(0.18))
                .border_2()
                .border_color(palette.accent)
                .child(label)
        };
        let is_alone = self.contents.layout.is_none();
        let (icon, text) = match layout {
            GroupLayout::Tabs => (Lucide::PanelTop, AppText::DropAsTab),
            GroupLayout::Stack if !is_alone => (Lucide::Rows2, AppText::DropHere),
            GroupLayout::Stack if index == 0 => (Lucide::Rows2, AppText::DropAbove),
            GroupLayout::Stack => (Lucide::Rows2, AppText::DropBelow),
        };
        let marked = marked(action_pill(icon, text, palette, cx));
        let offer = if is_alone && layout == GroupLayout::Stack {
            let scale = self.app.read(cx).config().ui_scale;
            v_flex()
                .absolute()
                .inset_0()
                .top(scaled_px(TITLE_BAR_HEIGHT_AT_100, scale))
                .when(index > 0, |this| this.justify_end())
                .child(marked.h(relative(0.5)))
        } else {
            div()
                .absolute()
                .inset_0()
                .child(marked.size_full())
                .when(!is_alone && !self.is_shaded(cx), |this| {
                    this.children(self.render_gap(index, layout, palette))
                })
        };
        Some(offer.into_any_element())
    }

    /// A line where a tile would go: before the one with this `index`, or after the last.
    pub(super) fn render_gap(
        &self,
        index: usize,
        layout: GroupLayout,
        palette: &NotePalette,
    ) -> Option<Div> {
        let visible = self.parts_scroll(layout).bounds();
        let line = gap_line(&self.parts(layout), index, layout, visible)?;
        let line = div()
            .debug_selector(|| "drop-line".into())
            .absolute()
            .left(line.left())
            .top(line.top())
            .w(line.size.width)
            .h(line.size.height)
            .bg(palette.accent);
        Some(line)
    }
}

#[cfg(test)]
pub(super) mod testing {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::test_app::TestApp;

    /// Lets the window of `host` offer to take the tiles of `guests`, with the pointer at
    /// `position` in it. Test windows have no place on a screen that would tell.
    pub(in crate::views::tile) fn offer_to_take(
        app: &TestApp,
        guests: &[usize],
        host: usize,
        position: Point<Pixels>,
        cx: &mut TestAppContext,
    ) -> Option<DropPlace> {
        let guests: Vec<_> = guests.iter().map(|index| app.notes[*index]).collect();
        let host = app.notes[host];
        let offer = cx.update(|cx| {
            let offer = Offer::of(host, position, &guests, guests[0], cx);
            TileDocking::shared(cx).update(cx, |docking, cx| docking.set(offer.clone(), cx));
            offer
        });
        cx.run_until_parked();
        offer.map(|offer| offer.place)
    }
}

#[cfg(test)]
mod tests {
    use floret_core::config::AppConfig;
    use gpui_kit::{AnyWindowHandle, TestAppContext};

    use super::testing::offer_to_take;
    use super::*;
    use crate::actions::{EditInPlace, ToggleTileShade};
    use crate::test_app::{TestApp, act_and_type, bounds, close, resize, view};
    use crate::views::tile::testing::{act, frame, front, join, windows};

    /// The app with a tile of the same size for each body, all in windows of their own.
    fn start(bodies: &[&str], cx: &mut TestAppContext) -> (TestApp, Vec<AnyWindowHandle>) {
        let app = TestApp::start(bodies, cx);
        let tiles: Vec<_> = app.notes.iter().map(|id| app.open_tile(*id, cx)).collect();
        for tile in &tiles {
            resize(*tile, size(px(300.), px(400.)), cx);
        }
        app.wait(Duration::from_secs(1), cx);
        (app, tiles)
    }

    fn let_go(cx: &mut TestAppContext) {
        cx.update(|cx| take_offer(cx).expect("an offer").accept(cx));
        cx.run_until_parked();
    }

    fn place(index: usize, layout: GroupLayout) -> Option<DropPlace> {
        Some(DropPlace { index, layout })
    }

    #[test]
    fn where_a_tile_is_let_go_on_another_one_decides_how_they_share_the_window() {
        let place = |y: f32| Some(DropPlace::next_to_one(px(y), px(40.), px(240.)));
        assert_eq!(place(10.), super::tests::place(1, GroupLayout::Tabs));
        assert_eq!(place(41.), super::tests::place(0, GroupLayout::Stack));
        assert_eq!(place(89.), super::tests::place(0, GroupLayout::Stack));
        assert_eq!(place(91.), super::tests::place(1, GroupLayout::Tabs));
        assert_eq!(place(189.), super::tests::place(1, GroupLayout::Tabs));
        assert_eq!(place(191.), super::tests::place(1, GroupLayout::Stack));
        assert_eq!(place(240.), super::tests::place(1, GroupLayout::Stack));
    }

    #[test]
    fn a_window_counts_once_the_pointer_has_rested_there() {
        let [first, second] = [NoteId::new(), NoteId::new()].map(Some);
        let checks = DWELL_TIME.as_millis().div_ceil(CHECK_INTERVAL.as_millis());
        let mut dwell = Dwell::default();
        for tile in [first, second, None, first] {
            for _ in 1..checks {
                assert!(!dwell.rests_on(tile), "only crossed");
            }
        }
        assert!(dwell.rests_on(first));
        assert!(dwell.rests_on(first));
        assert!(!dwell.rests_on(None));
        assert!(!dwell.rests_on(first), "from the beginning again");
    }

    #[test]
    fn the_window_that_a_drag_begins_over_does_not_count_at_first() {
        let [below, other] = [NoteId::new(), NoteId::new()].map(Some);
        for elsewhere in [None, other] {
            let mut dwell = Dwell {
                ignored: below,
                over: None,
            };
            assert!(!(0..100).any(|_| dwell.rests_on(below)));
            dwell.rests_on(elsewhere);
            assert!((0..100).any(|_| dwell.rests_on(below)));
        }
    }

    #[test]
    fn gaps_are_between_the_middles_of_the_parts() {
        let part = |left: f32| Bounds::new(point(px(left), px(10.)), size(px(100.), px(20.)));
        let parts = [part(0.), part(100.), part(200.)];
        let gap = |x: f32| gap_at(&parts, point(px(x), px(0.)), GroupLayout::Tabs);
        assert_eq!(
            [-5., 49., 51., 149., 151., 999.].map(gap),
            [0, 0, 1, 1, 2, 3]
        );
        assert_eq!(gap_at(&[], point(px(5.), px(5.)), GroupLayout::Tabs), 0);

        // The line is there, but never out of sight.
        let visible = Bounds::new(point(px(20.), px(10.)), size(px(200.), px(20.)));
        let line = |index| gap_line(&parts, index, GroupLayout::Tabs, visible);
        let left = |index| f32::from(line(index).expect("parts").left());
        assert_eq!([0, 1, 2, 3].map(left), [20., 100., 200., 217.]);
        assert_eq!(gap_line(&[], 0, GroupLayout::Tabs, visible), None);
    }

    #[gpui_kit::test]
    fn a_tile_let_go_over_another_one_shares_its_window(cx: &mut TestAppContext) {
        let (app, tiles) = start(&["first", "second", "third"], cx);
        let offered = offer_to_take(&app, &[1], 0, point(px(150.), px(200.)), cx);
        assert_eq!(offered, place(1, GroupLayout::Tabs));
        let_go(cx);
        assert_eq!(windows(&app, cx), [vec![0, 1], vec![2]]);
        assert_eq!(front(&app, tiles[0], cx), 1, "the one that came");
        assert_eq!(cx.update(|cx| cx.active_window()), Some(tiles[0]));
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);

        // From now on the others go to where the tabs are, or after the one in front.
        let tab = bounds(tiles[0], "tile-tab-0", cx).expect("drawn");
        let offered = offer_to_take(&app, &[2], 0, tab.origin + point(px(3.), px(3.)), cx);
        assert_eq!(offered, place(0, GroupLayout::Tabs));
        let offered = offer_to_take(&app, &[2], 0, point(px(3.), px(390.)), cx);
        assert_eq!(offered, place(2, GroupLayout::Tabs));
        let offered = offer_to_take(&app, &[2], 0, tab.center() + point(px(3.), px(0.)), cx);
        assert_eq!(offered, place(1, GroupLayout::Tabs));
        let_go(cx);
        assert_eq!(windows(&app, cx), [[0, 2, 1]]);
    }

    #[gpui_kit::test]
    fn a_window_with_several_tiles_goes_between_the_cards_of_a_stack(cx: &mut TestAppContext) {
        let (app, tiles) = start(&["first", "second", "third", "fourth"], cx);
        join(&app, 0, &[app.notes[1]], GroupLayout::Stack, cx);
        join(&app, 2, &[app.notes[3]], GroupLayout::Tabs, cx);
        resize(tiles[0], size(px(300.), px(400.)), cx);
        let second = bounds(tiles[0], "tile-card-1", cx).expect("drawn");
        let just_below = second.origin + point(px(20.), px(5.));
        let offered = offer_to_take(&app, &[2, 3], 0, just_below, cx);
        assert_eq!(offered, place(1, GroupLayout::Stack));
        let_go(cx);
        assert_eq!(windows(&app, cx), [[0, 2, 3, 1]]);
        assert_eq!(front(&app, tiles[0], cx), 2);
        assert_eq!(frame(&app, 3, cx).geometry.width, 300.);
        let groups = app.other_process().tile_groups().expect("read");
        assert_eq!(groups.iter().count(), 1);
    }

    #[gpui_kit::test]
    fn the_window_under_the_pointer_shows_what_it_offers(cx: &mut TestAppContext) {
        let (app, tiles) = start(&["host", "guest"], cx);
        let is_translucent = |cx: &mut TestAppContext| {
            [0, 1].map(|index| {
                view::<TileView>(tiles[index], cx).read_with(cx, |tile, _| tile.translucent)
            })
        };
        app.state.update(cx, |state, cx| {
            let config = AppConfig {
                tile_opacity: 1.,
                ..state.config().clone()
            };
            assert!(state.save_config(&config, cx));
        });
        cx.run_until_parked();
        assert_eq!(is_translucent(cx), [false, false]);

        offer_to_take(&app, &[1], 0, point(px(150.), px(60.)), cx);
        let above = bounds(tiles[0], "drop-area", cx).expect("marked");
        assert!(above.top() > px(30.), "the title is in neither half");
        assert!(above.bottom() < px(250.));
        assert_eq!(bounds(tiles[1], "drop-area", cx), None);
        assert_eq!(is_translucent(cx), [false, true], "to see what is behind");

        offer_to_take(&app, &[1], 0, point(px(150.), px(390.)), cx);
        let below = bounds(tiles[0], "drop-area", cx).expect("marked");
        assert!((below.top() - above.bottom()).abs() <= px(1.));
        cx.update(take_offer);
        cx.run_until_parked();
        assert_eq!(bounds(tiles[0], "drop-area", cx), None);
        assert_eq!(is_translucent(cx), [false, false]);
    }

    #[gpui_kit::test]
    fn a_line_shows_where_among_others_a_tile_goes(cx: &mut TestAppContext) {
        let (app, tiles) = start(&["first", "second", "third"], cx);
        join(&app, 0, &[app.notes[1]], GroupLayout::Stack, cx);
        resize(tiles[0], size(px(300.), px(400.)), cx);
        let second = bounds(tiles[0], "tile-card-1", cx).expect("drawn");
        offer_to_take(&app, &[2], 0, second.origin, cx);
        let line = bounds(tiles[0], "drop-line", cx).expect("marked");
        assert!((line.top() - second.top()).abs() <= px(1.5));
        assert!((line.size.width - second.size.width).abs() <= px(1.5));

        // One that is rolled up has nothing to go between.
        act(tiles[0], ToggleTileShade, cx);
        let offered = offer_to_take(&app, &[2], 0, point(px(50.), px(10.)), cx);
        assert_eq!(offered, place(1, GroupLayout::Stack));
        assert_eq!(bounds(tiles[0], "drop-line", cx), None);
        assert!(bounds(tiles[0], "drop-area", cx).is_some());
    }

    #[gpui_kit::test]
    fn a_window_that_stays_leaves_the_offers_for_its_tabs_alone(cx: &mut TestAppContext) {
        let (app, tiles) = start(&["host", "first", "second"], cx);
        app.state.update(cx, |state, cx| {
            assert!(state.change_config(|config| config.tile_docking = true, cx));
        });
        // The press that begins to drag a tab is one on its window as well.
        cx.update_window(tiles[1], |_, window, cx| {
            dock_after_drag(app.notes[1], window, cx);
        })
        .expect("the window is open");
        offer_to_take(&app, &[2], 0, point(px(150.), px(200.)), cx);
        app.wait(CHECK_INTERVAL * 5, cx);
        assert!(cx.update(|cx| has_offer(cx)));
        assert_eq!(
            windows(&app, cx),
            [[0], [1], [2]],
            "nobody has let go of it"
        );
    }

    #[gpui_kit::test]
    fn a_full_window_offers_nothing(cx: &mut TestAppContext) {
        let bodies = ["note"; MAX_GROUP_MEMBERS + 1];
        let app = TestApp::start(&bodies, cx);
        app.open_tile(app.notes[0], cx);
        join(
            &app,
            0,
            &app.notes[1..MAX_GROUP_MEMBERS - 1],
            GroupLayout::Tabs,
            cx,
        );
        let middle = point(px(100.), px(100.));
        let [last_but_one, last] = [MAX_GROUP_MEMBERS - 1, MAX_GROUP_MEMBERS];
        assert_eq!(
            offer_to_take(&app, &[last_but_one, last], 0, middle, cx),
            None
        );
        assert!(offer_to_take(&app, &[last], 0, middle, cx).is_some());
    }

    #[gpui_kit::test]
    fn what_is_written_in_a_dragged_tile_is_saved(cx: &mut TestAppContext) {
        let (app, tiles) = start(&["host", ""], cx);
        act_and_type(tiles[1], EditInPlace, "not saved yet", cx);
        assert_eq!(app.body_on_disk(app.notes[1]), "");
        offer_to_take(&app, &[1], 0, point(px(150.), px(200.)), cx);
        let_go(cx);
        assert_eq!(windows(&app, cx), [[0, 1]]);
        assert_eq!(app.body_on_disk(app.notes[1]), "not saved yet");
        close(tiles[0], cx);
    }
}
