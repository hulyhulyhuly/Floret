//! Where windows open: where they were, as long as that is on a display, and never right on
//! top of another one of their kind.

use floret_core::model::NoteGeometry;
use floret_platform::{placement, window_ext};
use gpui_kit::{
    AnyWindowHandle, App, AsyncApp, Bounds, DisplayId, Pixels, Point, Window, point, px, size,
};

use crate::theme::scaled_px;

/// How far a window is moved away from one that it would hide, at 100 % UI scale: so far
/// that the title bar of that one can be seen and clicked.
const CASCADE_STEP: f32 = 40.;
/// How often it is moved before that is given up.
const MAX_CASCADE_STEPS: u16 = 200;
/// GPUI has to know how wide the frame of a new window is to put it in its place. On Windows,
/// it takes the one that the window would have on the primary display.
const MISJUDGES_FRAMES: bool = cfg!(target_os = "windows");
/// More than that makes no difference.
const WIDEST_FRAME: Pixels = px(20.);

/// Where a window opens that had the bounds `saved`, and on which display. `None` if its
/// title bar, which is `bar_height` tall and which it is dragged by, is on none any more (a
/// monitor was unplugged).
pub(crate) fn place_again(
    saved: Bounds<Pixels>,
    bar_height: Pixels,
    cx: &App,
) -> Option<(Bounds<Pixels>, Option<DisplayId>)> {
    let displays = cx.displays();
    if displays.is_empty() {
        return Some((saved, None));
    }
    let areas: Vec<_> = displays.iter().map(|display| display.bounds()).collect();
    let (index, bounds) = place_on_display(saved, bar_height, &areas)?;
    Some((bounds, Some(displays[index].id())))
}

/// Which of `displays` a window with the bounds `saved` belongs to, and its bounds there.
/// `None` if its title bar is on none.
///
/// GPUI wants to know the display, and that the center of the window is on it.
/// Otherwise, it opens a large window in the middle of the primary display. So a window
/// that hangs over the edge by more than half comes back a little further in.
fn place_on_display(
    saved: Bounds<Pixels>,
    bar_height: Pixels,
    displays: &[Bounds<Pixels>],
) -> Option<(usize, Bounds<Pixels>)> {
    let bar = Bounds::new(saved.origin, size(saved.size.width, bar_height));
    let with_bar = displays
        .iter()
        .position(|display| display.intersects(&bar))?;
    let center = saved.center();
    let index = displays
        .iter()
        .position(|display| display.contains(&center))
        .unwrap_or(with_bar);
    let display = displays[index];
    // Off the very edge, which rounding to the pixels of the screen could cross.
    let margin = point(px(1.), px(1.));
    let inside = center
        .max(&(display.origin + margin))
        .min(&(display.bottom_right() - margin));
    let bounds = Bounds::new(saved.origin + (inside - center), saved.size);
    Some((index, bounds))
}

/// Whether so little of one of two windows can be seen behind the other that somebody
/// could take them for one.
pub(crate) fn hides(one: Bounds<Pixels>, other: Bounds<Pixels>, scale: f32) -> bool {
    let near = scaled_px(CASCADE_STEP, scale) * 0.5;
    let distance = one.origin - other.origin;
    distance.x.abs() < near && distance.y.abs() < near
}

/// Where a window opens that is to be at `wanted` but must not hide one of `others`: there,
/// or as many steps down and to the right as it takes. Where the `screen` ends, it goes on
/// at the other side.
pub(crate) fn cascaded(
    wanted: Bounds<Pixels>,
    others: &[Bounds<Pixels>],
    screen: Bounds<Pixels>,
    scale: f32,
) -> Bounds<Pixels> {
    let step = f32::from(scaled_px(CASCADE_STEP, scale));
    let along = |from: Pixels, start: Pixels, room: Pixels, steps: u16| {
        let moved = f32::from(from - start) + step * f32::from(steps);
        start + px(moved.rem_euclid(f32::from(room).max(1.)))
    };
    let room = screen.size - wanted.size;
    let moved = (1..=MAX_CASCADE_STEPS).map(|steps| {
        let left = along(wanted.left(), screen.left(), room.width, steps);
        let top = along(wanted.top(), screen.top(), room.height, steps);
        Bounds::new(point(left, top), wanted.size)
    });
    std::iter::once(wanted)
        .chain(moved)
        .find(|place| !others.iter().any(|other| hides(*place, *other, scale)))
        .unwrap_or(wanted)
}

/// The bounds that `geometry` stands for.
pub(crate) fn bounds_of(geometry: NoteGeometry) -> Bounds<Pixels> {
    Bounds::new(
        point(px(geometry.x), px(geometry.y)),
        size(px(geometry.width), px(geometry.height)),
    )
}

/// A window's current bounds in the form in which they are stored.
///
/// Uses the restorable bounds, the counterpart of
/// `WindowOptions::window_bounds`. `Window::bounds` is not: on Windows a
/// window with a custom title bar reports its client origin there, a few
/// pixels above where the same bounds would place it, so a tile would creep
/// upwards on every launch. Restorable bounds also skip maximization.
pub(crate) fn window_geometry(window: &Window) -> NoteGeometry {
    measure_frame(window);
    let bounds = window.window_bounds().get_bounds();
    NoteGeometry {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
    }
}

/// Makes sure that `window` gets the size it is asked for, and tells the one that it has,
/// also after it has come from a screen with another scale; see
/// [`window_ext::measure_frame`].
pub(crate) fn measure_frame(window: &Window) {
    if let Err(error) = window_ext::measure_frame(window) {
        tracing::debug!(%error, "cannot measure the frame of a window");
    }
}

/// Brings a new `window` to where it was `wanted`, if it has opened a little beside that: on
/// a display with another scale than the primary one. It would be stored there, and move a
/// little further with every start.
///
/// Must run outside of updates; see [`placement`].
pub(crate) fn insist_on_place(window: AnyWindowHandle, wanted: Point<Pixels>, cx: &AsyncApp) {
    if !MISJUDGES_FRAMES {
        return;
    }
    let found = cx.update(|cx| {
        window.update(cx, |_, window, _| {
            measure_frame(window);
            let offset = frame_error(wanted, window.window_bounds().get_bounds().origin)?;
            Some((window_ext::raw_handle(window).ok()?, offset))
        })
    });
    let Ok(Some((handle, offset))) = found else {
        return;
    };
    // SAFETY: GPUI destroys windows only on this thread, inside updates, and nothing runs
    // between taking the handle above and these calls, so the window is still alive.
    let result = unsafe { placement::placement(handle) }.and_then(|now| {
        let left = now.window.left + f64::from(offset.x) * now.logical_pixel;
        let top = now.window.top + f64::from(offset.y) * now.logical_pixel;
        // SAFETY: as above.
        unsafe { placement::move_window(handle, (left, top), false) }
    });
    if let Err(error) = result {
        tracing::debug!(%error, "cannot correct where a window has opened");
    }
}

/// How far a window at `now` is from where it was `wanted`, if that can be because of its
/// frame. One that is somewhere else was not to be seen where it was wanted.
fn frame_error(wanted: Point<Pixels>, now: Point<Pixels>) -> Option<Point<Pixels>> {
    let offset = wanted - now;
    let distance = offset.x.abs().max(offset.y.abs());
    (distance > px(0.5) && distance < WIDEST_FRAME).then_some(offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_that_has_just_missed_its_place_is_corrected() {
        let at = |x: f32, y: f32| point(px(x), px(y));
        let wanted = at(-1492., 300.);
        assert_eq!(frame_error(wanted, at(-1495., 299.)), Some(at(3., 1.)));
        // As good as a display with 150 % can do it.
        assert_eq!(frame_error(wanted, at(-1492.33, 300.)), None);
        assert_eq!(frame_error(wanted, at(760., 440.)), None, "in the middle");
    }

    #[test]
    fn a_window_comes_back_to_the_display_it_was_on() {
        let bounds =
            |x, y, width, height| Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
        // The primary one, and another on its left.
        let displays = [
            bounds(0., 0., 2560., 1700.),
            bounds(-1920., 0., 1920., 1080.),
        ];
        let place = |saved| place_on_display(saved, px(34.), &displays);

        for (index, saved) in [
            (0, bounds(100., 100., 320., 240.)),
            (1, bounds(-1500., 200., 320., 240.)),
            // Over the edge between the two, most of it on the left or on the right.
            (1, bounds(-200., 200., 320., 240.)),
            (0, bounds(-100., 200., 320., 240.)),
            // A bit of it is below the screen.
            (0, bounds(100., 1600., 320., 180.)),
        ] {
            assert_eq!(place(saved), Some((index, saved)), "{saved:?}");
        }

        // More than half of it is below the screen, or beside it.
        let low = bounds(100., 1650., 320., 240.);
        assert_eq!(place(low), Some((0, bounds(100., 1579., 320., 240.))));
        let left = bounds(-2200., 100., 320., 240.);
        assert_eq!(place(left), Some((1, bounds(-2079., 100., 320., 240.))));

        // On a monitor that is gone, or with a title bar that cannot be reached.
        assert_eq!(place(bounds(3000., 100., 320., 240.)), None);
        assert_eq!(place(bounds(100., -100., 320., 240.)), None);
    }

    #[test]
    fn windows_that_open_in_the_same_place_can_all_be_seen() {
        let screen = Bounds::new(point(px(-1000.), px(50.)), size(px(900.), px(700.)));
        let wanted = Bounds::centered_at(screen.center(), size(px(440.), px(380.)));
        for scale in [1., 1.5] {
            let mut open = Vec::new();
            for _ in 0..12 {
                let place = cascaded(wanted, &open, screen, scale);
                assert_eq!(place.intersect(&screen), place, "on the screen");
                assert!(!open.iter().any(|other| hides(place, *other, scale)));
                open.push(place);
            }
            assert_eq!(open[0], wanted, "as long as nothing is there");
            let step = px(CASCADE_STEP * scale);
            assert_eq!(open[1].origin, wanted.origin + point(step, step));
        }
        // Without any room, they are where they would be anyway.
        let large = Bounds::new(screen.origin, screen.size + screen.size);
        assert_eq!(cascaded(large, &[large], screen, 1.), large);
    }
}
