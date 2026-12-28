//! Gathering tiles: those of the notes that one is linked with go next to it. The ones that
//! are closed open for that. If the user takes it back, all of them are again what they were.
//!
//! GPUI moves no windows. This works through [`floret_platform::placement`], and only on
//! Windows and macOS.

use std::time::Duration;

use floret_core::model::NoteId;
use floret_platform::placement::{self, ScreenRect};
use floret_platform::window_ext::{self, RawWindowHandle};
use gpui_kit::{App, AsyncApp, Context, Window};

use super::group::linked_elsewhere;
use super::{TileView, restore_tile_window, with_tile};
use crate::actions::GatherLinkedTiles;
use crate::state::{FloretAppGlobal, TileLayer};
use crate::text::AppText;
use crate::tile_history::{Corner, GatheredTile, TileStand};
use crate::views::tile_placement::{MovedWindow, TILE_GAP, put_corner, tile_handle};

/// How often to look whether the windows of tiles that open are there, and how often at most.
const OPENING_CHECK: Duration = Duration::from_millis(30);
const MAX_OPENING_CHECKS: usize = 60;

impl TileView {
    pub(super) fn on_gather(
        &mut self,
        _: &GatherLinkedTiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.capabilities.placement {
            self.hint(AppText::TilesCannotBeMoved, cx);
        } else if !gather_linked_tiles(self.note_id, window, cx) {
            self.hint(AppText::NoLinkedTiles, cx);
        }
    }
}

/// Puts the tiles of the notes linked with `source` next to its own, the one of `window`.
/// Returns whether there are any.
fn gather_linked_tiles(source: NoteId, window: &mut Window, cx: &mut App) -> bool {
    let mut tiles = open_linked_tiles(source, cx);
    if tiles.is_empty() {
        return false;
    }
    window.activate_window();
    cx.spawn(async move |cx| {
        let notes: Vec<_> = tiles.iter().map(|tile| tile.note).collect();
        let corners = move_tiles(&notes, |cx| put_beside(source, &notes, cx), cx).await;
        for (tile, (before, now)) in tiles.iter_mut().zip(corners) {
            if let TileStand::At(corner) = &mut tile.from {
                *corner = before;
            }
            tile.to = TileStand::At(now);
        }
        cx.update(|cx| {
            let state = FloretAppGlobal::state(cx);
            state.update(cx, |state, _| state.remember_gathering(source, tiles));
        });
    })
    .detach();
    true
}

/// The windows with notes that are linked with `source`, but for its own. Those that are
/// closed open where they were.
fn open_linked_tiles(source: NoteId, cx: &mut App) -> Vec<GatheredTile> {
    let state = FloretAppGlobal::state(cx);
    let linked: Vec<_> = linked_elsewhere(source, state.read(cx)).collect();
    let mut tiles: Vec<GatheredTile> = Vec::new();
    for note in linked {
        let is_open = state.read(cx).windows.tile_windows.contains_key(&note);
        if !is_open {
            // With those that it was closed with.
            state.update(cx, |state, cx| state.mark_tile_open(note, cx));
        }
        let Some(frame) = state.read(cx).tile_frame(note) else {
            continue;
        };
        if tiles.iter().any(|tile| tile.unit == frame.unit) {
            continue;
        }
        let from = if is_open {
            TileStand::At(None)
        } else {
            // Not `open_tile_window`: on macOS its tile takes the focus later than the one
            // of `source` could take it back.
            restore_tile_window(note, cx);
            TileStand::Closed {
                x: frame.geometry.x,
                y: frame.geometry.y,
            }
        };
        tiles.push(GatheredTile {
            note,
            unit: frame.unit,
            from,
            to: TileStand::At(None),
        });
    }
    tiles
}

/// Brings `tiles` to where a step of [`AppState::step_tiles`](crate::state::AppState::step_tiles)
/// leads, which has closed those that it closes.
pub(super) fn follow_step(tiles: &[GatheredTile], cx: &mut App) {
    let mut places = Vec::new();
    for tile in tiles {
        if let TileStand::At(corner) = tile.to {
            places.push((tile.note, corner));
            if matches!(tile.from, TileStand::Closed { .. }) {
                restore_tile_window(tile.note, cx);
            }
        }
    }
    cx.spawn(async move |cx| {
        let notes: Vec<_> = places.iter().map(|(note, _)| *note).collect();
        move_tiles(&notes, |cx| put_at(&places, cx), cx).await;
    })
    .detach();
}

/// Lets `act` move the windows with the tiles of `notes`, as soon as all of them are there.
/// For each of these windows, that is no step of its own. Returns where they were, and where
/// they are now.
async fn move_tiles(
    notes: &[NoteId],
    act: impl FnOnce(&AsyncApp) -> floret_platform::Result<()>,
    cx: &AsyncApp,
) -> Vec<(Option<Corner>, Option<Corner>)> {
    for _ in 0..MAX_OPENING_CHECKS {
        let are_open = cx.update(|cx| {
            let state = FloretAppGlobal::state(cx).read(cx);
            let mut notes = notes.iter();
            notes.all(|note| state.windows.tile_windows.contains_key(note))
        });
        if are_open {
            break;
        }
        cx.background_executor().timer(OPENING_CHECK).await;
    }
    let before = for_each(notes, TileView::begin_move, cx);
    if let Err(error) = act(cx) {
        tracing::warn!(%error, "could not bring the tiles to their places");
    }
    let now = for_each(notes, TileView::end_move, cx);
    before.into_iter().zip(now).collect()
}

fn for_each(
    notes: &[NoteId],
    act: fn(&mut TileView, &mut Window, &mut Context<TileView>) -> Option<Corner>,
    cx: &AsyncApp,
) -> Vec<Option<Corner>> {
    cx.update(|cx| {
        let notes = notes.iter();
        notes
            .map(|note| with_tile(*note, cx, act).flatten())
            .collect()
    })
}

/// Puts the windows with the tiles of `notes` next to that of `source`.
///
/// Must run outside of updates; see [`placement`].
fn put_beside(source: NoteId, notes: &[NoteId], cx: &AsyncApp) -> floret_platform::Result<()> {
    let (source, tiles) = cx.update(|cx| {
        let notes = notes.iter();
        let tiles: Vec<_> = notes.filter_map(|note| window_of(*note, cx)).collect();
        (tile_handle(source, cx), tiles)
    });
    let Some(source) = source else {
        // Closed in the meantime.
        return Ok(());
    };
    // Twice, because a tile that comes from a screen with another scale changes its size on
    // the way.
    for _ in 0..2 {
        // SAFETY: GPUI destroys windows only on this thread, inside updates, and nothing runs
        // between taking the handles above and this call, so the windows are still alive.
        unsafe { arrange_beside(source, &tiles) }?;
    }
    Ok(())
}

/// Puts the window of each note at the corner that comes with it, if that is known.
///
/// Must run outside of updates; see [`placement`].
fn put_at(places: &[(NoteId, Option<Corner>)], cx: &AsyncApp) -> floret_platform::Result<()> {
    let tiles: Vec<_> = cx.update(|cx| {
        let known = places.iter().filter_map(|(note, corner)| {
            let corner = (*corner)?;
            Some((window_of(*note, cx)?, corner))
        });
        known.collect()
    });
    for (tile, corner) in tiles {
        // SAFETY: as in `put_beside`.
        unsafe { put_corner(&tile, corner) }?;
    }
    Ok(())
}

/// The window with the tile of `note`. If it is pinned to the desktop, it stays behind others.
fn window_of(note: NoteId, cx: &mut App) -> Option<MovedWindow> {
    let layer = FloretAppGlobal::state(cx).read(cx).tile_frame(note)?.layer;
    let (handle, width) = with_tile(note, cx, |_, window, _| {
        (window_ext::raw_handle(window), window.viewport_size().width)
    })?;
    Some(MovedWindow {
        handle: handle.ok()?,
        width,
        raise: layer != TileLayer::Desktop,
    })
}

/// Moves `tiles` next to `source`.
///
/// Must run outside of updates; see [`placement`].
///
/// # Safety
///
/// As for [`placement::placement`], for all of the windows.
unsafe fn arrange_beside(
    source: RawWindowHandle,
    tiles: &[MovedWindow],
) -> floret_platform::Result<()> {
    // SAFETY: forwarded from this function's own contract.
    let anchor = unsafe { placement::placement(source) }?;
    let sizes = tiles
        .iter()
        .map(|tile| {
            // SAFETY: as above.
            let placement = unsafe { placement::placement(tile.handle) }?;
            let ScreenRect { width, height, .. } = placement.window;
            Ok((width, height))
        })
        .collect::<floret_platform::Result<Vec<_>>>()?;
    let gap = TILE_GAP * anchor.logical_pixel;
    let places = placement::beside(anchor.window, &sizes, anchor.screen, gap);
    for (tile, place) in tiles.iter().zip(places) {
        // SAFETY: as above.
        unsafe { placement::move_window(tile.handle, place, tile.raise) }?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use floret_core::groups::GroupLayout;
    use floret_core::model::NoteGeometry;
    use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext, px, size};

    use super::*;
    use crate::actions::{RedoTileChange, UndoTileChange};
    use crate::test_app::{TestApp, close, press, resize};
    use crate::text::tr_app;
    use crate::views::tile::testing::{act, join, messages, start, windows};

    const GATHER: &str = "secondary-shift-l";

    fn link(app: &TestApp, source: usize, target: usize, cx: &mut TestAppContext) {
        let (source, target) = (app.notes[source], app.notes[target]);
        app.state
            .update(cx, |state, cx| state.toggle_note_link(source, target, cx));
        cx.run_until_parked();
    }

    /// Does what the key does, also where the desktop does not let programs move windows.
    fn gather(app: &TestApp, source: usize, tile: AnyWindowHandle, cx: &mut TestAppContext) {
        let source = app.notes[source];
        cx.update_window(tile, |_, window, cx| {
            assert!(gather_linked_tiles(source, window, cx));
        })
        .expect("the tile is open");
        cx.run_until_parked();
    }

    fn is_active(tile: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| cx.active_window()) == Some(tile)
    }

    fn activate(tile: AnyWindowHandle, cx: &mut TestAppContext) {
        cx.update_window(tile, |_, window, _| window.activate_window())
            .expect("the tile is open");
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn gathering_opens_the_tiles_of_all_linked_notes(cx: &mut TestAppContext) {
        let app = TestApp::start(&["first", "second", "third", "fourth"], cx);
        link(&app, 0, 1, cx);
        link(&app, 2, 0, cx);
        let tile = app.open_tile(app.notes[0], cx);
        gather(&app, 0, tile, cx);
        assert_eq!(windows(&app, cx), [[0], [1], [2]]);
        assert!(is_active(tile, cx), "keeps the focus");
    }

    #[gpui_kit::test]
    fn tiles_that_were_only_opened_for_it_close_again(cx: &mut TestAppContext) {
        let app = TestApp::start(&["source", "open", "closed", "alone"], cx);
        link(&app, 0, 1, cx);
        link(&app, 0, 2, cx);
        let tiles = [0, 1].map(|index| app.open_tile(app.notes[index], cx));
        // It has been open before, and it is as large as the user has made it.
        let place = NoteGeometry {
            x: 700.,
            y: 40.,
            ..NoteGeometry::default()
        };
        app.state.update(cx, |state, cx| {
            state.update_tile_geometry(app.notes[2], place, cx);
        });
        gather(&app, 0, tiles[0], cx);
        assert_eq!(windows(&app, cx), [[0], [1], [2]]);
        let opened = app.open_tile(app.notes[2], cx);
        resize(opened, size(px(500.), px(500.)), cx);
        app.wait(Duration::from_secs(1), cx);

        activate(tiles[0], cx);
        act(tiles[0], UndoTileChange, cx);
        assert_eq!(windows(&app, cx), [[0], [1]]);
        assert!(opened.update(cx, |_, _, _| ()).is_err());
        app.wait(Duration::from_secs(1), cx);
        let stored = app.on_disk(app.notes[2]);
        assert!(!stored.tile_open);
        assert_eq!((stored.geometry.x, stored.geometry.y), (place.x, place.y));

        act(tiles[0], RedoTileChange, cx);
        assert_eq!(windows(&app, cx), [[0], [1], [2]]);
        assert!(is_active(tiles[0], cx));
        act(tiles[0], RedoTileChange, cx);
        assert_eq!(windows(&app, cx), [[0], [1], [2]], "nothing more");

        // From the one that closes with it, the user goes back to where they have begun.
        let opened = app.open_tile(app.notes[2], cx);
        assert!(is_active(opened, cx));
        act(opened, UndoTileChange, cx);
        assert_eq!(windows(&app, cx), [[0], [1]]);
        assert!(is_active(tiles[0], cx));
    }

    #[gpui_kit::test]
    fn a_window_that_was_closed_as_a_whole_is_gathered_as_one(cx: &mut TestAppContext) {
        let (app, both) = start(&["one", "other", "source"], GroupLayout::Tabs, cx);
        app.state.update(cx, |state, cx| {
            state.detach_tile(app.notes[2], None, cx);
        });
        cx.run_until_parked();
        let source = app.open_tile(app.notes[2], cx);
        link(&app, 2, 0, cx);
        link(&app, 2, 1, cx);
        act(both, crate::actions::CloseAllTiles, cx);
        assert_eq!(windows(&app, cx), [[2]]);
        gather(&app, 2, source, cx);
        assert_eq!(windows(&app, cx), [vec![0, 1], vec![2]]);
        act(source, UndoTileChange, cx);
        assert_eq!(windows(&app, cx), [[2]]);
        act(source, RedoTileChange, cx);
        assert_eq!(windows(&app, cx), [vec![0, 1], vec![2]]);
    }

    #[gpui_kit::test]
    fn the_key_says_so_if_there_is_nothing_to_gather(cx: &mut TestAppContext) {
        let app = TestApp::start(&["first", "second"], cx);
        let messages = messages(&app, cx);
        let tile = app.open_tile(app.notes[0], cx);
        press(tile, GATHER, cx);
        cx.run_until_parked();
        let can_move = window_ext::WindowCapabilities::current().placement;
        let expected = if can_move {
            AppText::NoLinkedTiles
        } else {
            AppText::TilesCannotBeMoved
        };
        assert_eq!(*messages.borrow(), [cx.update(|cx| tr_app(cx, expected))]);
        messages.borrow_mut().clear();

        link(&app, 0, 1, cx);
        press(tile, GATHER, cx);
        cx.run_until_parked();
        assert_eq!(messages.borrow().is_empty(), can_move);
        assert_eq!(windows(&app, cx).len(), if can_move { 2 } else { 1 });

        // What shares the window is there already.
        join(&app, 0, &app.notes[1..], GroupLayout::Tabs, cx);
        messages.borrow_mut().clear();
        press(tile, GATHER, cx);
        cx.run_until_parked();
        assert_eq!(messages.borrow().len(), 1);
        close(tile, cx);
    }
}
