//! Where the main window is, and how its parts share the room in it. The next one opens
//! like this one.

use std::ops::Range;

use floret_core::session::WindowPlace;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, Bounds, Context, Focusable as _, Pixels, Size, Window, WindowBounds, WindowOptions, px,
};

use super::MainWindow;
use crate::actions::ToggleSidebar;
use crate::state::FloretAppGlobal;
use crate::theme::{current_ui_scale, px_at_100, scaled_px, ui_rems};
use crate::views::window_place::{bounds_of, place_again, window_geometry};
use crate::views::{TITLE_BAR_HEIGHT_AT_100, centered_window_options};

/// The smallest window at 100 % UI scale.
pub(super) const MIN_SIZE: Size<f32> = Size {
    width: 640.,
    height: 420.,
};
const FIRST_SIZE: Size<f32> = Size {
    width: 1080.,
    height: 720.,
};
/// Sidebar width and its drag range at 100 % UI scale.
const SIDEBAR_WIDTH: f32 = 280.;
const SIDEBAR_MIN_WIDTH: f32 = 200.;
const SIDEBAR_MAX_WIDTH: f32 = 440.;
/// How much of a narrow window the sidebar takes at most, if that is enough for it, and
/// however large the text is.
const SIDEBAR_MAX_SHARE: f32 = 0.4;
const SIDEBAR_LAST_SHARE: f32 = 0.5;

/// How to open the main window: where the last one was, or in the middle of the primary
/// display if there was none, or if its place is on no display any more.
pub(super) fn window_options(cx: &App) -> WindowOptions {
    let mut options = centered_window_options(FIRST_SIZE.width, FIRST_SIZE.height, MIN_SIZE, cx);
    let Some(place) = FloretAppGlobal::state(cx).read(cx).session().main_window else {
        return options;
    };
    let min = options.window_min_size.unwrap_or_default();
    let mut bounds = bounds_of(place.geometry);
    bounds.size = bounds.size.max(&min);
    let bar_height = scaled_px(TITLE_BAR_HEIGHT_AT_100, current_ui_scale(cx));
    let Some((mut bounds, display_id)) = place_again(bounds, bar_height, cx) else {
        return options;
    };
    // The display may be another one by now, or have another resolution.
    let display = display_id.and_then(|id| cx.find_display(id));
    if let Some(room) = display.map(|display| display.visible_bounds()) {
        let fitting = bounds.size.min(&room.size);
        if fitting != bounds.size {
            bounds = Bounds::centered_at(room.center(), fitting);
        }
    }
    options.window_bounds = Some(if place.is_maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    });
    options.display_id = display_id;
    options
}

/// How wide the sidebar can be, for a text size of `rem`.
pub(super) fn sidebar_range(window: &Window, rem: Pixels) -> Range<Pixels> {
    let width = window.viewport_size().width;
    let min = ui_rems(SIDEBAR_MIN_WIDTH).to_pixels(rem);
    let min = min.min(width * SIDEBAR_LAST_SHARE);
    let max = ui_rems(SIDEBAR_MAX_WIDTH).to_pixels(rem);
    min..max.min(width * SIDEBAR_MAX_SHARE).max(min)
}

impl MainWindow {
    pub(super) fn remember_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = WindowPlace {
            geometry: window_geometry(window),
            is_maximized: matches!(window.window_bounds(), WindowBounds::Maximized(_)),
        };
        self.app.update(cx, |state, cx| {
            state.remember(|session| session.main_window = Some(place), cx);
        });
    }

    // ----- The sidebar -----------------------------------------------------------

    pub(super) fn is_sidebar_shown(&self, cx: &App) -> bool {
        !self.app.read(cx).session().is_sidebar_hidden
    }

    pub(super) fn on_toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_shown = !self.is_sidebar_shown(cx);
        self.app
            .update(cx, |state, cx| state.show_sidebar(is_shown, cx));
        // Focus must not vanish with the search field, or the window would
        // stop receiving its shortcuts.
        if !is_shown && self.search.read(cx).focus_handle(cx).is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
    }

    /// How wide the user wants the sidebar to be, for a text size of `rem`.
    pub(super) fn sidebar_width(&self, rem: Pixels, cx: &App) -> Pixels {
        let at_100 = self.app.read(cx).session().sidebar_width;
        ui_rems(at_100.unwrap_or(SIDEBAR_WIDTH)).to_pixels(rem)
    }

    /// After the user has dragged its edge.
    pub(super) fn remember_sidebar_width(&mut self, cx: &mut Context<Self>) {
        let width = self.layout.read(cx).sizes().first().copied();
        let (Some(width), Some(rem)) = (width, self.sidebar_rem) else {
            return;
        };
        if self.is_sidebar_shown(cx) {
            let at_100 = px_at_100(width, rem);
            self.app.update(cx, |state, cx| {
                state.remember(|session| session.sidebar_width = Some(at_100), cx);
            });
        }
    }

    /// Gives the sidebar its width where the panel group does not: when the text size
    /// changes, which it knows nothing of, and when the sidebar has been hidden from the
    /// start. That is done after this frame, which the group learns the new limits from.
    pub(super) fn fit_sidebar(&mut self, rem: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_rem == Some(rem) || !self.is_sidebar_shown(cx) {
            return;
        }
        self.sidebar_rem = Some(rem);
        let width = self.sidebar_width(rem, cx);
        let layout = self.layout.clone();
        window.defer(cx, move |window, cx| {
            layout.update(cx, |layout, cx| layout.resize_panel(0, width, window, cx));
        });
    }

    /// How wide everything next to the sidebar is.
    pub(super) fn workspace_width(&self, window: &Window, cx: &App) -> Pixels {
        let rem = cx.theme().font_size;
        let sidebar = if self.is_sidebar_shown(cx) {
            let range = sidebar_range(window, rem);
            // While the edge is dragged, nothing is remembered yet.
            let width = self.layout.read(cx).sizes().first().copied();
            let width = width.unwrap_or_else(|| self.sidebar_width(rem, cx));
            width.max(range.start).min(range.end)
        } else {
            px(0.)
        };
        window.viewport_size().width - sidebar
    }
}

#[cfg(test)]
mod tests {
    use floret_core::model::NoteGeometry;
    use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext, size};

    use super::*;
    use crate::test_app::{TestApp, close, resize, view};

    fn bounds(window: AnyWindowHandle, cx: &mut TestAppContext) -> WindowBounds {
        cx.update_window(window, |_, window, _| window.window_bounds())
            .expect("the window is open")
    }

    /// How wide the sidebar is drawn, if it is.
    fn sidebar_width(window: AnyWindowHandle, cx: &mut TestAppContext) -> Option<Pixels> {
        Some(crate::test_app::bounds(window, "sidebar", cx)?.size.width)
    }

    #[gpui_kit::test]
    fn the_window_opens_where_it_was(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = app.open_main(cx);
        assert_eq!(
            bounds(window, cx).get_bounds().size,
            size(px(1080.), px(720.))
        );
        resize(window, size(px(900.), px(600.)), cx);
        close(window, cx);
        let window = app.open_main(cx);
        assert_eq!(
            bounds(window, cx).get_bounds().size,
            size(px(900.), px(600.))
        );
    }

    #[gpui_kit::test]
    fn it_is_on_a_display_and_large_enough(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let options = |geometry: NoteGeometry, is_maximized, cx: &mut TestAppContext| {
            let place = WindowPlace {
                geometry,
                is_maximized,
            };
            app.state.update(cx, |state, cx| {
                state.remember(|session| session.main_window = Some(place), cx);
            });
            cx.read(window_options).window_bounds.expect("a place")
        };
        let geometry = |x, y, width, height| NoteGeometry {
            x,
            y,
            width,
            height,
        };
        let last = geometry(30., 40., 900., 600.);
        assert_eq!(
            options(last, false, cx),
            WindowBounds::Windowed(bounds_of(last))
        );
        assert_eq!(
            options(last, true, cx),
            WindowBounds::Maximized(bounds_of(last))
        );
        let tiny = options(geometry(30., 40., 10., 10.), false, cx).get_bounds();
        assert_eq!(tiny.size, size(px(MIN_SIZE.width), px(MIN_SIZE.height)));
        let display = cx.read(|cx| cx.primary_display().expect("a display").visible_bounds());
        let huge = options(geometry(0., 0., 9000., 9000.), false, cx).get_bounds();
        assert_eq!(huge, display);
        let gone = options(geometry(-9000., 0., 900., 600.), false, cx).get_bounds();
        assert_eq!(
            gone,
            Bounds::centered_at(display.center(), size(px(1080.), px(720.)))
        );
    }

    #[gpui_kit::test]
    fn the_sidebar_is_as_it_was(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = app.open_main(cx);
        assert_eq!(sidebar_width(window, cx), Some(px(SIDEBAR_WIDTH)));
        let layout = view::<MainWindow>(window, cx).read_with(cx, |main, _| main.layout.clone());
        cx.update_window(window, |_, window, cx| {
            layout.update(cx, |layout, cx| {
                layout.resize_panel(0, px(330.), window, cx);
            });
        })
        .expect("the window is open");
        cx.run_until_parked();
        // It leaves the room that is new to the notes.
        resize(window, size(px(1600.), px(720.)), cx);
        assert_eq!(sidebar_width(window, cx), Some(px(330.)));

        cx.dispatch_action(window, ToggleSidebar);
        close(window, cx);
        let window = app.open_main(cx);
        assert_eq!(sidebar_width(window, cx), None);
        cx.dispatch_action(window, ToggleSidebar);
        cx.run_until_parked();
        assert_eq!(sidebar_width(window, cx), Some(px(330.)));
        // It goes with the text.
        app.zoom(1.5, cx);
        assert_eq!(sidebar_width(window, cx), Some(px(495.)));
        app.zoom(1., cx);
        assert_eq!(sidebar_width(window, cx), Some(px(330.)));

        // A narrow window has less room for it, but only for now.
        resize(window, size(px(700.), px(720.)), cx);
        assert_eq!(sidebar_width(window, cx), Some(px(280.)));
        let workspace = |cx: &mut TestAppContext| {
            let main = view::<MainWindow>(window, cx);
            cx.update_window(window, |_, window, cx| {
                main.read(cx).workspace_width(window, cx)
            })
            .expect("the window is open")
        };
        assert_eq!(workspace(cx), px(420.));
        resize(window, size(px(1600.), px(720.)), cx);
        assert_eq!(sidebar_width(window, cx), Some(px(330.)));
        assert_eq!(workspace(cx), px(1270.));
    }
}
