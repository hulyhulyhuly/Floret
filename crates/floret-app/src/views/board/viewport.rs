//! Which part of a board is in sight, and where that is in the window.

use floret_core::boards::{Area, Camera, MAX_ZOOM, MIN_ZOOM};
use gpui_kit::{Bounds, Pixels, Point, point, px, size};

/// Zooming goes in steps of this factor, too small to be seen. Text is drawn anew for each
/// size that it is shown in, and GPUI keeps all of them, so there have to be only so many.
const FINEST_STEP: f32 = 1.02;
/// The space around what is brought into sight, in pixels of the window at 100 % UI scale.
const MARGIN: f32 = 32.;

/// The part of a window that shows a board, and what it shows of that.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Viewport {
    pub bounds: Bounds<Pixels>,
    pub ui_scale: f32,
    pub camera: Camera,
}

impl Viewport {
    /// How many pixels of the window are one of the board.
    pub fn scale(&self) -> f32 {
        self.camera.zoom * self.ui_scale
    }

    /// The point of the board at `position` in the window.
    pub fn to_board(self, position: Point<Pixels>) -> (f32, f32) {
        let offset = position - self.bounds.origin;
        (
            self.camera.x + offset.x.as_f32() / self.scale(),
            self.camera.y + offset.y.as_f32() / self.scale(),
        )
    }

    /// Where a point of the board is, from the upper left corner of what shows it.
    pub fn place(self, (x, y): (f32, f32)) -> Point<Pixels> {
        point(
            px((x - self.camera.x) * self.scale()),
            px((y - self.camera.y) * self.scale()),
        )
    }

    /// [`Self::place`] of something with a size.
    pub fn place_of(self, area: Area) -> Bounds<Pixels> {
        Bounds::new(
            self.place((area.x, area.y)),
            size(
                px(area.width * self.scale()),
                px(area.height * self.scale()),
            ),
        )
    }

    /// The part of the board that is in sight.
    pub fn in_sight(self) -> Area {
        let Camera { x, y, .. } = self.camera;
        let size = self.bounds.size;
        Area::new(
            x,
            y,
            size.width.as_f32() / self.scale(),
            size.height.as_f32() / self.scale(),
        )
    }

    /// The camera after the board was dragged by `offset`.
    pub fn dragged(self, offset: Point<Pixels>) -> Camera {
        Camera {
            x: self.camera.x - offset.x.as_f32() / self.scale(),
            y: self.camera.y - offset.y.as_f32() / self.scale(),
            ..self.camera
        }
        .sanitized()
    }

    /// The camera at another zoom. What is at `position` in the window stays there.
    pub fn zoomed(self, zoom: f32, position: Point<Pixels>) -> Camera {
        let (x, y) = self.to_board(position);
        let zoom = stepped(zoom);
        let shrunk = self.camera.zoom / zoom;
        Camera {
            x: x - (x - self.camera.x) * shrunk,
            y: y - (y - self.camera.y) * shrunk,
            zoom,
        }
        .sanitized()
    }

    /// The camera that shows all of `area` in the middle, as large as possible, but not
    /// larger than its natural size.
    pub fn fitted(self, area: Area) -> Camera {
        let room = |length: Pixels| (length.as_f32() / self.ui_scale - 2. * MARGIN).max(1.);
        let zoom = (room(self.bounds.size.width) / area.width.max(1.))
            .min(room(self.bounds.size.height) / area.height.max(1.))
            .min(1.);
        // Rounded down, or else it might not fit.
        let zoom = steps(zoom).floor();
        self.centered(area, from_steps(zoom))
    }

    fn centered(self, area: Area, zoom: f32) -> Camera {
        let sight = Self {
            camera: Camera {
                zoom,
                ..self.camera
            },
            ..self
        }
        .in_sight();
        let (x, y) = area.center();
        Camera {
            x: x - sight.width / 2.,
            y: y - sight.height / 2.,
            zoom,
        }
        .sanitized()
    }

    /// The camera closest to this one with `area` in sight, with some space around it. If
    /// there is not enough room, its upper left corner is.
    pub fn with_in_sight(self, area: Area) -> Camera {
        let sight = self.in_sight();
        let margin = MARGIN / self.camera.zoom;
        let area = area.grown_by(margin);
        let moved = |start: f32, length: f32, from: f32, to: f32| {
            if from < start || to - from > length {
                from
            } else {
                start.max(to - length)
            }
        };
        Camera {
            x: moved(sight.x, sight.width, area.x, area.right()),
            y: moved(sight.y, sight.height, area.y, area.bottom()),
            ..self.camera
        }
        .sanitized()
    }
}

/// The closest zoom that there is.
fn stepped(zoom: f32) -> f32 {
    let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    if zoom == MIN_ZOOM || zoom == MAX_ZOOM {
        // No number of steps leads exactly there.
        return zoom;
    }
    from_steps(steps(zoom).round())
}

/// How many steps a zoom is away from the natural size.
fn steps(zoom: f32) -> f32 {
    zoom.ln() / FINEST_STEP.ln()
}

fn from_steps(steps: f32) -> f32 {
    FINEST_STEP.powf(steps).clamp(MIN_ZOOM, MAX_ZOOM)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport(camera: Camera) -> Viewport {
        Viewport {
            bounds: Bounds::new(point(px(280.), px(40.)), size(px(800.), px(600.))),
            ui_scale: 1.,
            camera,
        }
    }

    fn camera(x: f32, y: f32, zoom: f32) -> Camera {
        Camera { x, y, zoom }
    }

    #[track_caller]
    fn assert_close(actual: (f32, f32), expected: (f32, f32)) {
        let is_close = (actual.0 - expected.0).abs() < 0.05 && (actual.1 - expected.1).abs() < 0.05;
        assert!(is_close, "{actual:?} instead of {expected:?}");
    }

    #[test]
    fn points_of_the_window_and_the_board_belong_together() {
        let viewport = Viewport {
            ui_scale: 1.5,
            ..viewport(camera(100., 50., 2.))
        };
        assert_eq!(viewport.scale(), 3.);
        assert_eq!(viewport.to_board(point(px(280.), px(40.))), (100., 50.));
        assert_eq!(viewport.to_board(point(px(310.), px(100.))), (110., 70.));
        assert_eq!(viewport.place((110., 70.)), point(px(30.), px(60.)));
        assert_eq!(
            viewport.place_of(Area::new(100., 50., 20., 10.)),
            Bounds::new(point(px(0.), px(0.)), size(px(60.), px(30.)))
        );
        assert_eq!(viewport.in_sight().width, 800. / 3.);
    }

    #[test]
    fn the_board_follows_the_pointer() {
        let camera = viewport(camera(0., 0., 2.)).dragged(point(px(30.), px(-10.)));
        assert_eq!((camera.x, camera.y), (-15., 5.));
    }

    #[test]
    fn zooming_leaves_what_is_under_the_pointer_there() {
        let pointer = point(px(680.), px(240.));
        let before = viewport(camera(100., 50., 1.));
        for zoom in [0.1, 0.5, 1.3, 3.] {
            let after = viewport(before.zoomed(zoom, pointer));
            assert_close(after.to_board(pointer), before.to_board(pointer));
        }
        assert_eq!(before.zoomed(9., pointer).zoom, MAX_ZOOM);
        assert_eq!(before.zoomed(0.01, pointer).zoom, MIN_ZOOM);
    }

    #[test]
    fn there_are_only_so_many_zooms() {
        assert_eq!(stepped(1.), 1.);
        assert_eq!(stepped(1.005), 1.);
        let mut zooms: Vec<_> = (0..30_000).map(|n| stepped(n as f32 / 10_000.)).collect();
        zooms.dedup();
        assert!(zooms.len() < 180, "{}", zooms.len());
        assert!(zooms.iter().all(|zoom| stepped(*zoom) == *zoom));
    }

    #[test]
    fn everything_can_be_brought_into_sight() {
        let before = viewport(camera(5_000., 5_000., 3.));
        for area in [
            Area::new(-300., 20., 4_000., 700.),
            Area::new(0., 0., 100., 2_000.),
        ] {
            let after = viewport(before.fitted(area));
            let sight = after.in_sight();
            assert!(sight.x <= area.x && sight.right() >= area.right());
            assert!(sight.y <= area.y && sight.bottom() >= area.bottom());
            assert_close(sight.center(), area.center());
        }
        let small = before.fitted(Area::new(0., 0., 100., 50.));
        assert_eq!(small.zoom, 1., "no larger than it is");
        assert_eq!(before.fitted(Area::default()).zoom, 1.);
    }

    #[test]
    fn the_board_moves_no_further_than_it_has_to() {
        let before = viewport(camera(0., 0., 1.));
        let moved = |x: f32, y: f32| {
            let camera = before.with_in_sight(Area::new(x, y, 200., 100.));
            (camera.x, camera.y)
        };
        assert_eq!(moved(300., 200.), (0., 0.), "in sight already");
        assert_eq!(moved(-100., 200.), (-132., 0.));
        assert_eq!(moved(700., 200.), (132., 0.));
        assert_eq!(moved(300., 1_000.), (0., 532.));
        let large = before.with_in_sight(Area::new(500., 500., 2_000., 100.));
        assert_eq!(large.x, 468., "its left end");
    }
}
