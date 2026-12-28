//! Taking back what the user has done to a tile, and doing it again: they move its window,
//! resize it or roll it up, put notes into it or take them out, and link it with others or
//! gather those. What it was is remembered by [`crate::tile_history`].
//!
//! The system only tells that a window is somewhere else now. So a step goes from one place
//! where it has come to rest to the next one, however often the user stops on the way. What
//! Floret does by itself, such as to grow with a larger text, begins anew instead.

use floret_core::model::{NoteGeometry, NoteId};
use floret_platform::placement;
use gpui_kit::{App, Context, Window};

use super::gathering::follow_step;
use super::{TileView, needs_resize, persistable_geometry, tile_window_size};
use crate::actions::{RedoTileChange, UndoTileChange};
use crate::open_board::HistoryStep;
use crate::tile_history::{Corner, TilePlace, TileStep};
use crate::views::note_links::tell_link_step;
use crate::views::tile_placement::{bring_to, corner_of};
use crate::views::update_view_in;

/// Whether the user may have hold of a window right now. In tests, that would be whoever runs
/// them.
pub(super) fn is_held() -> bool {
    !cfg!(test) && placement::user_input().may_move_window()
}

impl TileView {
    /// Where the window stands, unless it cannot be brought back there.
    fn place_now(&self, window: &Window, cx: &App) -> Option<TilePlace> {
        // Nobody can take a window out of full screen here, nor out of being maximized where
        // windows cannot be moved.
        let is_stuck =
            window.is_fullscreen() || (window.is_maximized() && !self.capabilities.placement);
        if is_stuck || !window.is_visible() {
            return None;
        }
        let frame = self.frame(window, cx)?;
        let scale = self.app.read(cx).config().ui_scale;
        // Not the stored bounds, which stay the same when Windows puts the window into a half
        // of the screen.
        let size = window.viewport_size();
        let shown = NoteGeometry {
            width: size.width.into(),
            height: size.height.into(),
            ..frame.geometry
        };
        let geometry = persistable_geometry(&frame, shown, self.pending_unshade_height, scale);
        Some(TilePlace {
            corner: corner_of(window),
            width: geometry.width,
            height: geometry.height,
            shaded: frame.shaded,
        })
    }

    /// The window stands still. If it is somewhere else than the last time, the user can go
    /// back there.
    pub(super) fn rest_here(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = self.place_now(window, cx);
        let before = std::mem::replace(&mut self.rest, now);
        if let (Some(from), Some(to)) = (before, now)
            && !from.looks_like(&to)
        {
            let note_id = self.note_id;
            self.app
                .update(cx, |state, _| state.remember_tile_place(note_id, from, to));
        }
    }

    /// The user may be about to move the window.
    pub(super) fn before_drag(&mut self, window: &Window, cx: &App) {
        if self.rest.is_none() {
            self.rest = self.place_now(window, cx);
        }
    }

    /// Something is about to be done to several windows. Whatever the user has done to one of
    /// them comes before that, even if it has not come to rest yet.
    pub(super) fn save_all_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_bounds(window, cx);
        let own = window.window_handle();
        for other in self.app.read(cx).windows.tile_handles() {
            if other != own {
                update_view_in::<Self>(other, cx, Self::save_bounds);
            }
        }
    }

    /// Floret is about to move the window, for something that is about several of them.
    /// Returns where it is.
    pub(super) fn begin_move(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Corner> {
        self.save_bounds(window, cx);
        self.rest.take()?.corner
    }

    /// Floret has moved it. Returns where it is now.
    pub(super) fn end_move(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Corner> {
        self.save_bounds(window, cx);
        self.rest?.corner
    }

    pub(super) fn on_undo(
        &mut self,
        _: &UndoTileChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_step(HistoryStep::Undo, window, cx);
    }

    pub(super) fn on_redo(
        &mut self,
        _: &RedoTileChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_step(HistoryStep::Redo, window, cx);
    }

    fn take_step(&mut self, step: HistoryStep, window: &mut Window, cx: &mut Context<Self>) {
        if is_held() {
            return;
        }
        self.save_all_bounds(window, cx);
        let note_id = self.note_id;
        let taken = self
            .app
            .update(cx, |state, cx| state.step_tiles(note_id, step, cx));
        match taken {
            Some(TileStep::Place { to, .. }) => self.go_to(to, window, cx),
            // The note may be in another window now. The user goes with it.
            Some(TileStep::Windows { .. }) => self.turn_to(note_id, window, cx),
            Some(TileStep::Links(links)) => tell_link_step(&links, cx),
            Some(TileStep::Gathering { source, tiles }) => {
                // This window may have been opened for that, and closes now.
                let windows = &self.app.read(cx).windows;
                let is_open = windows.tile_windows.contains_key(&note_id);
                self.turn_to(if is_open { note_id } else { source }, window, cx);
                follow_step(&tiles, cx);
            }
            None => {}
        }
    }

    /// Brings the user to the window with the tile of `id`, if that is not this one.
    fn turn_to(&self, id: NoteId, window: &Window, cx: &mut Context<Self>) {
        let shown = self.app.read(cx).windows.tile_windows.get(&id);
        if let Some(other) = shown.copied()
            && other != window.window_handle()
        {
            other
                .update(cx, |_, window, _| window.activate_window())
                .ok();
        }
    }

    fn go_to(&mut self, place: TilePlace, window: &mut Window, cx: &mut Context<Self>) {
        let Some(frame) = self.frame(window, cx) else {
            return;
        };
        let geometry = NoteGeometry {
            width: place.width,
            height: place.height,
            ..frame.geometry
        };
        let note_id = self.note_id;
        self.app.update(cx, |state, cx| {
            state.update_tile_geometry(note_id, geometry, cx);
            state.set_tile_shaded(note_id, place.shaded, cx);
        });
        self.sync_window(window, cx);
        let scale = self.app.read(cx).config().ui_scale;
        let size = tile_window_size(geometry, place.shaded, scale);
        self.rest = None;
        self.going_back = Some(cx.spawn_in(window, async move |this, cx| {
            bring_to(place.corner, size, cx).await;
            this.update_in(cx, |this, window, cx| {
                // The user may go on at once. If the system takes its time, only what they do
                // later counts.
                if !needs_resize(window.viewport_size(), size) {
                    this.rest = this.place_now(window, cx);
                }
            })
            .ok();
        }));
        self.wait_for_rest(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use floret_core::groups::GroupLayout;
    use gpui_kit::{AnyWindowHandle, Pixels, Size, TestAppContext, point, px, size};

    use super::*;
    use crate::actions::{DetachTile, EditInPlace, ToggleTileLayout, ToggleTileShade};
    use crate::test_app::{TestApp, act_and_type, grant_resize, press, resize, view};
    use crate::views::tile::docking::take_offer;
    use crate::views::tile::docking::testing::offer_to_take;
    use crate::views::tile::testing::{act, frame, front, start, windows};

    const UNDO: &str = "secondary-z";
    const REDO: &str = "secondary-y";

    /// The app with a tile of its own for each body, all of them at rest.
    fn tiles(bodies: &[&str], cx: &mut TestAppContext) -> (TestApp, Vec<AnyWindowHandle>) {
        let app = TestApp::start(bodies, cx);
        let tiles: Vec<_> = app.notes.iter().map(|id| app.open_tile(*id, cx)).collect();
        for tile in &tiles {
            resize(*tile, size(px(300.), px(400.)), cx);
        }
        rest(&app, cx);
        (app, tiles)
    }

    fn rest(app: &TestApp, cx: &mut TestAppContext) {
        app.wait(Duration::from_secs(1), cx);
    }

    /// Presses `keys` in `window`, and returns how large that is afterwards.
    fn size_after(keys: &str, window: AnyWindowHandle, cx: &mut TestAppContext) -> Size<Pixels> {
        press(window, keys, cx);
        cx.run_until_parked();
        grant_resize(window, cx)
    }

    #[gpui_kit::test]
    fn a_tile_goes_back_to_the_sizes_that_it_had(cx: &mut TestAppContext) {
        let (app, tiles) = tiles(&["first", "second"], cx);
        let [first, second] = tiles[..] else {
            panic!("two tiles");
        };
        let sizes = [(300., 400.), (400., 300.), (500., 500.)].map(|(w, h)| size(px(w), px(h)));
        resize(first, sizes[1], cx);
        rest(&app, cx);
        // On the way, which is no step.
        resize(first, size(px(450.), px(450.)), cx);
        app.wait(Duration::from_millis(300), cx);
        resize(first, sizes[2], cx);
        // Right after that, without waiting for it to come to rest.
        assert_eq!(size_after(UNDO, first, cx), sizes[1]);
        assert_eq!(size_after(UNDO, first, cx), sizes[0]);
        assert_eq!(
            size_after(UNDO, first, cx),
            sizes[0],
            "from the beginning on"
        );
        assert_eq!(
            size_after(REDO, second, cx),
            sizes[0],
            "nothing to do again"
        );
        assert_eq!(size_after(REDO, first, cx), sizes[1]);
        rest(&app, cx);
        assert_eq!(size_after("secondary-shift-z", first, cx), sizes[2]);
        rest(&app, cx);
        let stored = app.on_disk(app.notes[0]).geometry;
        assert_eq!((stored.width, stored.height), (500., 500.));

        // Something else instead of that, right away.
        size_after(UNDO, first, cx);
        app.wait(Duration::from_millis(50), cx);
        resize(first, size(px(350.), px(350.)), cx);
        rest(&app, cx);
        assert_eq!(size_after(REDO, first, cx), size(px(350.), px(350.)));
        assert_eq!(size_after(UNDO, first, cx), sizes[1]);
    }

    #[gpui_kit::test]
    fn rolling_a_tile_up_can_be_taken_back(cx: &mut TestAppContext) {
        let (app, tiles) = tiles(&["note"], cx);
        let tile = tiles[0];
        let is_shaded = |cx: &mut TestAppContext| frame(&app, 0, cx).shaded;
        act(tile, ToggleTileShade, cx);
        let rolled_up = grant_resize(tile, cx);
        resize(tile, size(px(500.), rolled_up.height), cx);
        rest(&app, cx);
        assert_eq!(size_after(UNDO, tile, cx), rolled_up);
        assert!(is_shaded(cx));
        assert_eq!(size_after(UNDO, tile, cx), size(px(300.), px(400.)));
        assert!(!is_shaded(cx));
        assert_eq!(size_after(REDO, tile, cx), rolled_up);
        assert!(is_shaded(cx));

        // One that was squeezed so much that it was rolled up, in a single step.
        size_after(UNDO, tile, cx);
        rest(&app, cx);
        resize(tile, size(px(350.), px(50.)), cx);
        rest(&app, cx);
        assert!(is_shaded(cx));
        grant_resize(tile, cx);
        rest(&app, cx);
        assert_eq!(size_after(UNDO, tile, cx), size(px(300.), px(400.)));
        assert!(!is_shaded(cx));
        // Or only a little, so that it has grown back.
        rest(&app, cx);
        resize(tile, size(px(350.), px(100.)), cx);
        rest(&app, cx);
        let grown_back = grant_resize(tile, cx);
        assert_eq!(grown_back, size(px(350.), px(120.)));
        rest(&app, cx);
        assert_eq!(size_after(UNDO, tile, cx), size(px(300.), px(400.)));
        assert_eq!(size_after(REDO, tile, cx), grown_back);
    }

    #[gpui_kit::test]
    fn what_floret_does_itself_is_no_step(cx: &mut TestAppContext) {
        let (app, tiles) = tiles(&["note"], cx);
        let tile = tiles[0];
        resize(tile, size(px(320.), px(130.)), cx);
        rest(&app, cx);
        app.zoom(1.5, cx);
        let grown = grant_resize(tile, cx);
        assert!(grown.height > px(130.));
        rest(&app, cx);
        app.zoom(1., cx);
        rest(&app, cx);
        assert_eq!(size_after(UNDO, tile, cx), size(px(300.), px(400.)));
    }

    #[gpui_kit::test]
    fn while_the_user_writes_the_keys_are_about_the_text(cx: &mut TestAppContext) {
        let (app, tiles) = tiles(&["text"], cx);
        let tile = tiles[0];
        resize(tile, size(px(500.), px(500.)), cx);
        rest(&app, cx);
        act_and_type(tile, EditInPlace, "more ", cx);
        assert_eq!(size_after(UNDO, tile, cx), size(px(500.), px(500.)));
        assert!(view::<TileView>(tile, cx).read_with(cx, |tile, _| tile.is_editing()));
        press(tile, "escape", cx);
        cx.run_until_parked();
        assert_eq!(app.body_on_disk(app.notes[0]), "text");
        assert_eq!(size_after(UNDO, tile, cx), size(px(300.), px(400.)));
    }

    #[gpui_kit::test]
    fn tiles_that_were_put_together_part_again(cx: &mut TestAppContext) {
        let (app, tiles) = tiles(&["host", "guest"], cx);
        let guest = app.on_disk(app.notes[1]).geometry;
        offer_to_take(&app, &[1], 0, point(px(150.), px(390.)), cx).expect("room");
        cx.update(|cx| take_offer(cx).expect("an offer").accept(cx));
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [[0, 1]]);
        let together = grant_resize(tiles[0], cx);
        rest(&app, cx);
        act(tiles[0], ToggleTileLayout, cx);
        grant_resize(tiles[0], cx);

        assert_eq!(size_after(UNDO, tiles[0], cx), together);
        assert_eq!(px(frame(&app, 0, cx).geometry.height), together.height);
        act(tiles[0], UndoTileChange, cx);
        assert_eq!(windows(&app, cx), [[0], [1]]);
        assert_eq!(app.on_disk(app.notes[1]).geometry, guest);
        assert_eq!(grant_resize(tiles[0], cx), size(px(300.), px(400.)));
        // The user is where the note is that they have let go there.
        let own = app.open_tile(app.notes[1], cx);
        assert_eq!(cx.update(|cx| cx.active_window()), Some(own));

        act(own, RedoTileChange, cx);
        assert_eq!(windows(&app, cx), [[0, 1]]);
        assert_eq!(cx.update(|cx| cx.active_window()), Some(tiles[0]));
        assert_eq!(front(&app, tiles[0], cx), 1);
        assert_eq!(grant_resize(tiles[0], cx), together);
        act(tiles[0], RedoTileChange, cx);
        let group = app
            .state
            .read_with(cx, |state, _| state.tile_group(app.notes[0]).cloned());
        assert_eq!(group.expect("a group").layout(), GroupLayout::Tabs);
    }

    #[gpui_kit::test]
    fn a_tile_that_has_left_comes_back_to_its_place(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        app.state.update(cx, |state, cx| {
            state.bring_tile_to_front(app.notes[1], cx);
        });
        cx.run_until_parked();
        act(window, DetachTile, cx);
        assert_eq!(windows(&app, cx), [vec![0, 2], vec![1]]);
        let own = app.open_tile(app.notes[1], cx);
        rest(&app, cx);
        resize(own, size(px(600.), px(600.)), cx);
        rest(&app, cx);

        // It has been resized since then.
        act(own, UndoTileChange, cx);
        assert_eq!(windows(&app, cx), [vec![0, 2], vec![1]]);
        act(own, UndoTileChange, cx);
        assert_eq!(windows(&app, cx), [[0, 1, 2]]);
        assert!(own.update(cx, |_, _, _| ()).is_err(), "closed");
        assert_eq!(front(&app, window, cx), 1);
        assert_eq!(cx.update(|cx| cx.active_window()), Some(window));
    }
}
