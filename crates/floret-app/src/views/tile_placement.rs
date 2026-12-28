//! Where tiles stand on the desktop: finds a place for one that opens, next to another one
//! if a link has led there, lines up a tile that is moved close to another one or to the
//! edge of the screen, and brings one back to where it was.
//!
//! GPUI moves no windows, so the last two work through [`floret_platform::placement`],
//! and only on Windows and macOS.

use std::time::Duration;

use floret_core::model::{NoteGeometry, NoteId};
use floret_platform::placement::{self, Placement, ScreenRect, UserInput};
use floret_platform::window_ext::{self, RawWindowHandle, WindowCapabilities};
use gpui_kit::{
    AnyWindowHandle, App, AsyncWindowContext, Bounds, DisplayId, Pixels, Size, Window, point, px,
};

use crate::state::FloretAppGlobal;
use crate::theme::scaled_px;
use crate::tile_history::Corner;
use crate::views::tile::{needs_resize, open_tile_window, tile_window_size};
use crate::views::tile_links::TileLinks;
use crate::views::window_place::{cascaded, hides, place_again};
use crate::views::{TITLE_BAR_HEIGHT_AT_100, beside};

/// Between tiles that stand next to each other. In logical pixels, as is the next one.
pub(super) const TILE_GAP: f64 = 8.;
/// How far a tile moves by itself when it is let go.
const SNAP_REACH: f64 = 10.;
/// How often to look whether the user has let go of a tile.
const DRAG_CHECK_INTERVAL: Duration = Duration::from_millis(30);

// ----- Opening -------------------------------------------------------------

/// Where the window with the tile of `id` opens, and on which display.
///
/// That is where it was, or the middle of the primary display when that is on no display any
/// more (a monitor was unplugged). There it could lie right on another tile, so that nobody
/// sees that there are two, and then it opens next to that. So does one that opens for the
/// first time, `by_user`, wherever it would cover others: nobody has chosen its place. One
/// that comes back by itself to where the user has left it stays there.
pub(super) fn opening_place(
    id: NoteId,
    by_user: bool,
    cx: &App,
) -> Option<(Bounds<Pixels>, Option<DisplayId>)> {
    let state = FloretAppGlobal::state(cx).read(cx);
    let scale = state.config().ui_scale;
    let stored = |id: NoteId| {
        let frame = state.tile_frame(id)?;
        let geometry = frame.geometry.sanitized();
        let origin = point(px(geometry.x), px(geometry.y));
        let size = tile_window_size(geometry, frame.shaded, scale);
        Some((Bounds::new(origin, size), geometry.has_place()))
    };
    let (saved, has_place) = stored(id)?;
    let found = place_again(saved, scaled_px(TITLE_BAR_HEIGHT_AT_100, scale), cx);
    let is_chosen = has_place && found.is_some();
    let (place, display) = found.unwrap_or_else(|| (Bounds::centered(None, saved.size, cx), None));
    if is_chosen && !by_user {
        return Some((place, display));
    }

    // As they are stored: those that open together have no window yet.
    let own = state.front_of(id);
    let open = state.notes().iter().filter(|note| note.tile_open);
    let others: Vec<_> = open
        .filter(|note| note.id != own && state.front_of(note.id) == note.id)
        .filter_map(|note| Some(stored(note.id)?.0))
        .collect();
    let is_in_the_way = |other: &Bounds<Pixels>| {
        hides(place, *other, scale) || (by_user && !is_chosen && place.intersects(other))
    };
    if !others.iter().any(is_in_the_way) {
        return Some((place, display));
    }
    let screen = display
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display())
        .map_or(place, |display| display.visible_bounds());
    let place = free_place(place, &others, screen)
        .unwrap_or_else(|| cascaded(place, &others, screen, scale));
    Some((place, display))
}

/// The nearest place for a tile that wants to be at `wanted` where it covers none of
/// `others`: in the same row, or else in the next one with room.
fn free_place(
    wanted: Bounds<Pixels>,
    others: &[Bounds<Pixels>],
    screen: Bounds<Pixels>,
) -> Option<Bounds<Pixels>> {
    let gap = px(TILE_GAP as f32);
    let size = wanted.size;
    let last = screen.bottom_right() - point(size.width, size.height);
    // It stands right next to one of them, if not where it wants to be.
    let mut lefts = vec![wanted.left()];
    let mut tops = vec![wanted.top()];
    for other in others {
        lefts.extend([other.right() + gap, other.left() - gap - size.width]);
        tops.extend([other.bottom() + gap, other.top() - gap - size.height]);
    }
    lefts.retain(|left| (screen.left()..=last.x).contains(left));
    tops.retain(|top| (screen.top()..=last.y).contains(top));
    lefts.sort_by_key(|left| (*left - wanted.left()).abs());
    tops.sort_by_key(|top| (*top - wanted.top()).abs());
    let is_free = |place: &Bounds<Pixels>| others.iter().all(|other| !place.intersects(other));
    tops.iter().find_map(|top| {
        let mut row = lefts
            .iter()
            .map(|left| Bounds::new(point(*left, *top), size));
        row.find(is_free)
    })
}

// ----- Following a link ----------------------------------------------------

/// Shows the tile of `id` after a click on a link in the tile of `window`. One that is
/// open already lights up for a moment. Any other opens next to that tile and not where it
/// was last, which may be far away or covered.
pub(super) fn open_tile_beside(id: NoteId, window: &Window, cx: &mut App) {
    let state = FloretAppGlobal::state(cx);
    if state.read(cx).windows.tile_windows.contains_key(&id) {
        TileLinks::shared(cx).update(cx, |links, cx| links.flash(id, cx));
    } else if let Some(geometry) = place_beside(id, window, cx) {
        state.update(cx, |state, cx| state.update_tile_geometry(id, geometry, cx));
    }
    open_tile_window(id, cx);
}

/// Where the tile of `id`, in a window of its own, stands next to the one of `window`
/// without covering others, if that can be told and tiles can be put there.
pub(super) fn place_beside(id: NoteId, window: &Window, cx: &mut App) -> Option<NoteGeometry> {
    if !WindowCapabilities::current().placement {
        return None;
    }
    let display = window.display(cx)?;
    let (geometry, size, tiles) = {
        let state = FloretAppGlobal::state(cx).read(cx);
        let note = state.note(id)?;
        let geometry = note.geometry.sanitized();
        let size = tile_window_size(geometry, note.shaded, state.config().ui_scale);
        (geometry, size, state.windows.tile_handles())
    };
    // Those on another display do not count. If its scale is another one, too, their bounds
    // only seem to be in the way.
    let bounds_here = |tile: AnyWindowHandle, cx: &mut App| -> Option<Bounds<Pixels>> {
        let here = tile.update(cx, |_, window, cx| {
            let is_here = window.display(cx)?.id() == display.id();
            is_here.then(|| window.window_bounds().get_bounds())
        });
        // Not for the tile of `window`, which is in use.
        here.ok()?
    };
    let others: Vec<_> = tiles
        .into_iter()
        .filter_map(|tile| bounds_here(tile, cx))
        .collect();
    let anchor = window.window_bounds().get_bounds();
    let place = beside(anchor, size, display.visible_bounds(), &others).origin;
    Some(NoteGeometry {
        x: place.x.into(),
        y: place.y.into(),
        ..geometry
    })
}

// ----- The windows of tiles ------------------------------------------------

/// The windows of all open tiles but the one of `id`, for what GPUI cannot do. Each comes
/// with the note that is in front in it.
pub(super) fn other_tiles(id: NoteId, cx: &mut App) -> Vec<(NoteId, RawWindowHandle)> {
    let state = FloretAppGlobal::state(cx).read(cx);
    let own = state.front_of(id);
    let open = state.windows.tile_windows.keys().copied();
    let fronts: Vec<_> = open
        .filter(|other| state.is_tile_in_front(*other) && *other != own)
        .collect();
    fronts
        .into_iter()
        .filter_map(|other| Some((other, tile_handle(other, cx)?)))
        .collect()
}

/// The window that shows the tile of `id`, unless that is the one being updated.
pub(super) fn tile_handle(id: NoteId, cx: &mut App) -> Option<RawWindowHandle> {
    let state = FloretAppGlobal::state(cx).read(cx);
    let window = *state.windows.tile_windows.get(&id)?;
    let handle = window.update(cx, |_, window, _| window_ext::raw_handle(window));
    handle.ok()?.ok()
}

// ----- Snapping ------------------------------------------------------------

/// Lines up the tile of `id`, the one of `window`, with what is near when the user lets
/// go of it, unless
/// [`AppConfig::tile_snapping`](floret_core::config::AppConfig::tile_snapping) is off.
///
/// To be called when they press the mouse button on the tile, which is how a drag begins.
/// Its moves would not tell: Windows can be set to move a window only once, at the end,
/// and then nothing distinguishes that from a move by another program.
pub(super) fn snap_after_drag(id: NoteId, window: &mut Window, cx: &mut App) {
    if !FloretAppGlobal::state(cx).read(cx).config().tile_snapping {
        return;
    }
    let before = window.bounds();
    window
        .spawn(cx, async move |cx| {
            let input = drag_ended(cx).await;
            let is_moved = cx.update(|window, _| is_moved(before, window));
            if is_moved.unwrap_or(false) && !input.place_freely {
                snap(id, cx);
            }
        })
        .detach();
}

/// Whether `window`, which was at `before`, has been moved since then and not resized.
pub(super) fn is_moved(before: Bounds<Pixels>, window: &Window) -> bool {
    let now = window.bounds();
    // It gets another size also where the system does that when it is let go. A screen
    // with another scale changes it, too, but by less than a pixel.
    let grown = now.size - before.size;
    let is_same_size = grown.width.abs() < px(1.) && grown.height.abs() < px(1.);
    now.origin != before.origin && is_same_size
}

/// Waits until the user has let go of the mouse button and it is known where the window
/// is then. Tells what else they were doing when they let go.
async fn drag_ended(cx: &AsyncWindowContext) -> UserInput {
    let executor = cx.background_executor();
    loop {
        executor.timer(DRAG_CHECK_INTERVAL).await;
        let input = placement::user_input();
        if input.button || input.in_move_loop {
            continue;
        }
        executor.timer(placement::SETTLE_TIME).await;
        // Otherwise the next drag has begun.
        if !placement::user_input().button {
            return input;
        }
    }
}

/// Lines up the tile of `id`, the one of the window of `cx`.
///
/// Must run outside of updates; see [`placement`].
fn snap(id: NoteId, cx: &mut AsyncWindowContext) {
    let handles = cx.update(|window, cx| {
        let tile = window_ext::raw_handle(window).ok()?;
        Some((tile, other_tiles(id, cx)))
    });
    let Ok(Some((tile, others))) = handles else {
        return;
    };
    // SAFETY: GPUI destroys windows only on this thread, inside updates, and nothing runs
    // between taking the handles above and this call, so the windows are still alive.
    if let Err(error) = unsafe { line_up(tile, &others) } {
        tracing::warn!(%error, "could not line up the tile");
    }
}

/// Moves `tile` a little, so that it stands well among `others` and on the screen.
///
/// Must run outside of updates; see [`placement`].
///
/// # Safety
///
/// As for [`placement::placement`], for all of the windows.
unsafe fn line_up(
    tile: RawWindowHandle,
    others: &[(NoteId, RawWindowHandle)],
) -> floret_platform::Result<()> {
    // SAFETY: forwarded from this function's own contract.
    let let_go = unsafe { placement::placement(tile) }?;
    let others = others
        .iter()
        // SAFETY: as above.
        .map(|(_, other)| Ok(unsafe { placement::placement(*other) }?.window))
        .collect::<floret_platform::Result<Vec<_>>>()?;
    let reach = SNAP_REACH * let_go.logical_pixel;
    let gap = TILE_GAP * let_go.logical_pixel;
    if let Some(place) = placement::snapped(let_go.window, &others, let_go.screen, reach, gap) {
        // SAFETY: as above.
        unsafe { placement::move_window(tile, place, false) }?;
    }
    Ok(())
}

// ----- Going back ----------------------------------------------------------

/// The upper left corner of what the user sees of `window`. `None` where the system tells
/// nobody.
pub(super) fn corner_of(window: &Window) -> Option<Corner> {
    if !WindowCapabilities::current().placement {
        return None;
    }
    let handle = window_ext::raw_handle(window).ok()?;
    // SAFETY: nobody can close the window as long as it is borrowed.
    match unsafe { placement::placement(handle) } {
        Ok(Placement { window, .. }) => Some((window.left, window.top)),
        Err(error) => {
            tracing::warn!(%error, "cannot tell where the tile is");
            None
        }
    }
}

/// Moves the tile of the window of `cx` to a `corner` where it was before, and gives it the
/// `size` that it had there.
///
/// It stays where it is if it would be on no screen there: one that has been unplugged, for
/// example.
pub(super) async fn bring_to(
    corner: Option<Corner>,
    size: Size<Pixels>,
    cx: &mut AsyncWindowContext,
) {
    // First of all, because a logical pixel can be of another size on the screen there.
    move_to(corner, size.width, cx);
    cx.update(|window, _| {
        if needs_resize(window.viewport_size(), size) {
            window.resize(size);
        }
    })
    .ok();
    // Systems do that a little later, and it is up to them which corner stays.
    cx.background_executor().timer(DRAG_CHECK_INTERVAL).await;
    move_to(corner, size.width, cx);
}

/// Moves the window of `cx` to `corner`, where it is about to have this `width`.
///
/// Must run outside of updates; see [`placement`].
fn move_to(corner: Option<Corner>, width: Pixels, cx: &mut AsyncWindowContext) {
    let Some(corner) = corner else {
        return;
    };
    let Ok(Ok(handle)) = cx.update(|window, _| window_ext::raw_handle(window)) else {
        return;
    };
    let tile = MovedWindow {
        handle,
        width,
        raise: false,
    };
    // SAFETY: as in `snap`.
    if let Err(error) = unsafe { put_corner(&tile, corner) } {
        tracing::warn!(%error, "could not bring the tile back to where it was");
    }
}

/// A window with tiles that goes to another place.
pub(super) struct MovedWindow {
    pub handle: RawWindowHandle,
    /// That it has, or is about to get.
    pub width: Pixels,
    /// Whether it comes to the front of its layer.
    pub raise: bool,
}

/// Moves `tile` to `corner`, unless its title could not be seen there.
///
/// Must run outside of updates; see [`placement`].
///
/// # Safety
///
/// As for [`placement::placement`].
pub(super) unsafe fn put_corner(tile: &MovedWindow, corner: Corner) -> floret_platform::Result<()> {
    // Twice: on a screen with another scale, a logical pixel is of another size.
    for _ in 0..2 {
        // SAFETY: forwarded from this function's own contract.
        let Placement { logical_pixel, .. } = unsafe { placement::placement(tile.handle) }?;
        let title = ScreenRect {
            left: corner.0,
            top: corner.1,
            width: f64::from(tile.width) * logical_pixel,
            height: f64::from(TITLE_BAR_HEIGHT_AT_100) * logical_pixel,
        };
        if placement::is_on_screen(title)? {
            // SAFETY: as above.
            unsafe { placement::move_window(tile.handle, corner, tile.raise) }?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use floret_core::storage::NoteStore as _;
    use gpui_kit::{AppContext as _, TestAppContext, size};

    use super::*;
    use crate::test_app::{TestApp, close};
    use crate::views::tile::close_tile_window;
    use crate::views::window_place::bounds_of;

    #[gpui_kit::test]
    fn a_link_opens_a_tile_next_to_the_one_it_is_in(cx: &mut TestAppContext) {
        let app = TestApp::start(&["first", "second", "third"], cx);
        let place = |index: usize, cx: &TestAppContext| {
            let id = app.notes[index];
            let geometry =
                |state: &crate::state::AppState| state.note(id).map(|note| note.geometry);
            app.state
                .read_with(cx, |state, _| geometry(state))
                .expect("the note")
        };
        let tile = app.open_tile(app.notes[0], cx);
        let follow_link = |index: usize, cx: &mut TestAppContext| {
            let id = app.notes[index];
            cx.update_window(tile, |_, window, cx| open_tile_beside(id, window, cx))
                .expect("the tile is open");
            cx.run_until_parked();
        };

        follow_link(1, cx);
        follow_link(2, cx);
        let (first, second, third) = (place(0, cx), place(1, cx), place(2, cx));
        assert_eq!((second.x, second.y), (first.x + first.width + 8., first.y));
        assert_ne!(
            (third.x, third.y),
            (second.x, second.y),
            "not over the second"
        );

        // One that is open stays where it is.
        follow_link(1, cx);
        assert_eq!(place(1, cx), second);
        let in_front = cx.update(|cx| cx.active_window());
        let windows = app
            .state
            .read_with(cx, |state, _| state.windows.tile_windows.clone());
        assert_eq!(in_front, windows.get(&app.notes[1]).copied());
        close(tile, cx);
    }

    /// Where the tiles of `notes` are according to the disk.
    fn stored_places(app: &TestApp, notes: &[NoteId]) -> Vec<Bounds<Pixels>> {
        let store = app.other_process();
        let load = |id: &NoteId| store.load(*id).expect("the note").geometry;
        notes.iter().map(|id| bounds_of(load(id))).collect()
    }

    fn overlaps(places: &[Bounds<Pixels>]) -> bool {
        let mut pairs = (0..places.len()).flat_map(|b| (0..b).map(move |a| (a, b)));
        pairs.any(|(a, b)| places[a].intersects(&places[b]))
    }

    #[gpui_kit::test]
    fn tiles_opened_one_after_the_other_do_not_cover_each_other(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"; 7], cx);
        // Without waiting for the windows, as when several are opened at once.
        cx.update(|cx| {
            for id in &app.notes {
                open_tile_window(*id, cx);
            }
        });
        cx.run_until_parked();
        let places = stored_places(&app, &app.notes);
        assert!(!overlaps(&places), "{places:?}");

        assert_eq!(places[0], bounds_of(NoteGeometry::default()));
        assert_eq!(places[1].top(), places[0].top(), "next to the first one");

        // One that is open already stays where it is.
        app.open_tile(app.notes[3], cx);
        assert_eq!(stored_places(&app, &app.notes), places);

        // Where one has been, the next one opens. It does not come back on top of that.
        let moved = NoteGeometry {
            x: 131.,
            y: 125.,
            ..NoteGeometry::default()
        };
        let [first, second] = [app.notes[0], app.notes[1]];
        cx.update(|cx| close_tile_window(second, cx));
        cx.run_until_parked();
        app.state.update(cx, |state, cx| {
            state.update_tile_geometry(second, moved, cx);
        });
        app.open_tile(second, cx);
        let places = stored_places(&app, &app.notes);
        assert!(!overlaps(&places), "{places:?}");
        // But it may cover others by choice, as long as both can be seen.
        cx.update(|cx| close_tile_window(second, cx));
        cx.run_until_parked();
        let moved = NoteGeometry { x: 200., ..moved };
        app.state.update(cx, |state, cx| {
            state.update_tile_geometry(second, moved, cx);
        });
        app.open_tile(second, cx);
        assert_eq!(stored_places(&app, &[second]), [bounds_of(moved)]);
        assert!(overlaps(&stored_places(&app, &[first, second])));
    }

    #[gpui_kit::test]
    fn a_pile_of_tiles_is_spread_when_they_come_back(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"; 5], cx);
        // As an earlier version has left them, and two that the user has put there.
        let same = NoteGeometry {
            x: 700.,
            y: 640.,
            ..NoteGeometry::default()
        };
        app.state.update(cx, |state, cx| {
            for id in &app.notes {
                state.mark_tile_open(*id, cx);
            }
            for id in &app.notes[3..] {
                state.update_tile_geometry(*id, same, cx);
            }
        });
        cx.update(crate::commands::restore_tiles);
        cx.run_until_parked();
        let places = stored_places(&app, &app.notes);
        assert!(!overlaps(&places[..4]), "{places:?}");
        assert_eq!(places[3..], [bounds_of(same); 2]);
    }

    #[test]
    fn a_tile_goes_to_the_nearest_free_place() {
        let at = |x: f32, y: f32| Bounds::new(point(px(x), px(y)), size(px(300.), px(200.)));
        let screen = Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(600.)));
        let find = |wanted: Bounds<Pixels>, others: &[Bounds<Pixels>]| {
            free_place(wanted, others, screen).map(|place| place.origin)
        };
        let wanted = at(50., 50.);
        assert_eq!(find(wanted, &[]), Some(wanted.origin));
        // First the row is filled, and then the next one.
        let mut open = Vec::new();
        for expected in [(50., 50.), (358., 50.), (666., 50.), (50., 258.)] {
            let place = find(wanted, &open).expect("room");
            assert_eq!(place, at(expected.0, expected.1).origin);
            open.push(at(expected.0, expected.1));
        }
        // To the left where there is nothing on the right.
        assert_eq!(
            find(at(690., 50.), &[at(700., 50.)]),
            Some(at(392., 50.).origin)
        );
        // The screen is full.
        let large = Bounds::new(screen.origin, screen.size);
        assert_eq!(find(wanted, &[large]), None);
    }
}
