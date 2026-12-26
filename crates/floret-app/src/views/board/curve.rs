//! The way of a line from one card to another.

use floret_core::boards::{Area, CardSide, facing_sides};
use gpui_kit::{Path, PathBuilder, Pixels, Point};

/// How long the head of an arrow is, and how far it reaches to either side.
const ARROW: (f32, f32) = (11., 5.);
/// How far a line goes straight out of a card before it bends, in proportion to its
/// length, and within which limits.
const REACH: f32 = 0.45;
const MIN_REACH: f32 = 24.;
const MAX_REACH: f32 = 220.;
/// Into how many straight pieces a line is divided to find out how far something is from
/// it. The pieces of a long one are still closer to it than a pointer can tell.
const PIECES: usize = 24;

type Place = (f32, f32);

/// A cubic Bézier curve between two cards, in the pixels of the board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Curve {
    points: [Place; 4],
    /// The sides it is on, if there is an arrow at the start and at the end.
    arrows: [Option<CardSide>; 2],
}

impl Curve {
    /// From one card to the other, with an arrow there, and at the start as well if it
    /// goes `both_ways`.
    pub fn between(from: Area, to: Area, both_ways: bool) -> Self {
        let (from_side, to_side) = facing_sides(from, to);
        Self::new(
            (from_side.middle_of(from), from_side),
            (to_side.middle_of(to), to_side),
            [both_ways.then_some(from_side), Some(to_side)],
        )
    }

    /// From a side of a card to a point that is not on one, such as the pointer.
    pub fn to_point(from: Area, side: CardSide, to: Place) -> Self {
        let start = side.middle_of(from);
        let end_side = opposite(side);
        Self::new((start, side), (to, end_side), [None, Some(end_side)])
    }

    fn new(
        (start, start_side): (Place, CardSide),
        (end, end_side): (Place, CardSide),
        arrows: [Option<CardSide>; 2],
    ) -> Self {
        // The line ends where the head of the arrow begins.
        let from = arrows[0].map_or(start, |side| moved(start, side, ARROW.0));
        let to = arrows[1].map_or(end, |side| moved(end, side, ARROW.0));
        let length = length_of(from, to);
        // Between two close cards it would go too far, and come back.
        let reach = (length * REACH).clamp(MIN_REACH, MAX_REACH).min(length);
        Self {
            points: [
                from,
                moved(from, start_side, reach),
                moved(to, end_side, reach),
                to,
            ],
            arrows,
        }
    }

    /// The point halfway from one card to the other, where a label goes. The heads of the
    /// arrows are part of the way, or a label would not fit between two close cards.
    pub fn middle(&self) -> Place {
        let [first, last] = self.arrows.map(|side| side.map_or(0., |_| ARROW.0));
        let length: f32 = self.pieces().map(|(from, to)| length_of(from, to)).sum();
        let mut rest = (first + length + last) / 2. - first;
        for (from, to) in self.pieces() {
            let length = length_of(from, to);
            if rest < length {
                let part = (rest / length).max(0.);
                return (
                    from.0 + (to.0 - from.0) * part,
                    from.1 + (to.1 - from.1) * part,
                );
            }
            rest -= length;
        }
        self.points[3]
    }

    /// The line as straight pieces, from its start to its end.
    fn pieces(&self) -> impl Iterator<Item = (Place, Place)> {
        let step = |piece: usize| self.at(piece as f32 / PIECES as f32);
        (0..PIECES).map(move |piece| (step(piece), step(piece + 1)))
    }

    fn at(&self, t: f32) -> Place {
        let s = 1. - t;
        let parts = [s * s * s, 3. * s * s * t, 3. * s * t * t, t * t * t];
        let sum = |of: fn(Place) -> f32| {
            let products = self.points.iter().zip(parts);
            products.map(|(point, part)| of(*point) * part).sum()
        };
        (sum(|point| point.0), sum(|point| point.1))
    }

    /// An area that all of it is in, not always the smallest one.
    pub fn bounds(&self) -> Area {
        let spots = self.points.iter().map(|(x, y)| Area::new(*x, *y, 0., 0.));
        Area::around(spots)
            .unwrap_or_default()
            .grown_by(ARROW.0.max(ARROW.1))
    }

    /// Whether it goes past a point at most `distance` away. Costs little for the many
    /// lines that are somewhere else.
    pub fn passes(&self, place: Place, distance: f32) -> bool {
        self.bounds().grown_by(distance).contains(place) && self.distance_to(place) <= distance
    }

    fn distance_to(&self, place: Place) -> f32 {
        self.pieces()
            .map(|(from, to)| distance_to_piece(place, from, to))
            .fold(f32::INFINITY, f32::min)
    }

    /// The line as it is drawn, `width` wide. `place` tells where a point of the board is
    /// in the window.
    pub fn line(
        &self,
        width: Pixels,
        dashes: Option<&[Pixels]>,
        place: impl Fn(Place) -> Point<Pixels>,
    ) -> Option<Path> {
        let mut path = PathBuilder::stroke(width);
        if let Some(dashes) = dashes {
            path = path.dash_array(dashes);
        }
        let [from, control_a, control_b, to] = self.points.map(place);
        path.move_to(from);
        path.cubic_bezier_to(to, control_a, control_b);
        path.build().ok()
    }

    /// The heads of its arrows, as they are drawn.
    pub fn arrow_heads(
        &self,
        place: impl Fn(Place) -> Point<Pixels>,
    ) -> impl Iterator<Item = Path> {
        self.arrow_corners().filter_map(move |[tip, left, right]| {
            let mut path = PathBuilder::fill();
            path.move_to(place(tip));
            path.line_to(place(left));
            path.line_to(place(right));
            path.close();
            path.build().ok()
        })
    }

    /// The corners of the heads of its arrows, the tip first.
    fn arrow_corners(&self) -> impl Iterator<Item = [Place; 3]> {
        let ends = [self.points[0], self.points[3]];
        ends.into_iter().zip(self.arrows).filter_map(|(end, side)| {
            let side = side?;
            let (x, y) = side.outwards();
            // To either side of the end, seen in the direction of the line.
            let across = (y * ARROW.1, x * ARROW.1);
            Some([
                moved(end, side, -ARROW.0),
                (end.0 + across.0, end.1 + across.1),
                (end.0 - across.0, end.1 - across.1),
            ])
        })
    }
}

/// `length` further out from `side`.
fn moved((x, y): Place, side: CardSide, length: f32) -> Place {
    let (dx, dy) = side.outwards();
    (x + dx * length, y + dy * length)
}

fn opposite(side: CardSide) -> CardSide {
    match side {
        CardSide::Top => CardSide::Bottom,
        CardSide::Right => CardSide::Left,
        CardSide::Bottom => CardSide::Top,
        CardSide::Left => CardSide::Right,
    }
}

fn length_of(from: Place, to: Place) -> f32 {
    (to.0 - from.0).hypot(to.1 - from.1)
}

fn distance_to_piece(place: Place, from: Place, to: Place) -> f32 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = dx.mul_add(dx, dy * dy);
    let along = (place.0 - from.0).mul_add(dx, (place.1 - from.1) * dy);
    let part = if length > 0. {
        (along / length).clamp(0., 1.)
    } else {
        0.
    };
    (place.0 - from.0 - dx * part).hypot(place.1 - from.1 - dy * part)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use gpui_kit::{point, px};

    use super::*;

    const LEFT: Area = Area::new(0., 0., 200., 100.);
    const RIGHT: Area = Area::new(500., 300., 200., 100.);

    #[test]
    fn a_curve_goes_from_one_card_to_the_other() {
        let curve = Curve::between(LEFT, RIGHT, false);
        assert_eq!(curve.at(0.), (200., 50.));
        assert_eq!(curve.at(1.), (500. - ARROW.0, 350.), "up to the arrow");
        // It leaves the card, and reaches the other one, at a right angle.
        let [from, control_a, control_b, to] = curve.points;
        assert!(control_a.0 > from.0 && control_a.1 == from.1);
        assert!(control_b.0 < to.0 && control_b.1 == to.1);

        let both = Curve::between(LEFT, RIGHT, true);
        assert_eq!(both.at(0.), (200. + ARROW.0, 50.));
        let tips = |curve: Curve| {
            curve
                .arrow_corners()
                .map(|[tip, ..]| tip)
                .collect::<Vec<_>>()
        };
        assert_eq!(tips(both), [(200., 50.), (500., 350.)]);
        assert_eq!(tips(curve), [(500., 350.)]);
    }

    #[test]
    fn a_label_goes_halfway_between_the_cards() {
        let is_close =
            |(x, y): Place, (to_x, to_y): Place| (x - to_x).abs() < 0.6 && (y - to_y).abs() < 0.6;
        let both = Curve::between(LEFT, RIGHT, true);
        assert!(is_close(both.middle(), (350., 200.)), "{:?}", both.middle());
        // Straight down, over a gap with little more room than the arrow needs.
        let below = Curve::between(LEFT, LEFT.moved_by((0., 125.)), false).middle();
        assert!(is_close(below, (100., 112.5)), "{below:?}");
        // The start of the line is behind the arrow at its end.
        let touching = Curve::between(LEFT, LEFT.moved_by((0., 100.)), false).middle();
        let distance = length_of(touching, (100., 100.));
        assert!(distance < 2. * ARROW.0, "{touching:?}");
    }

    #[test]
    fn a_curve_can_end_at_the_pointer() {
        let curve = Curve::to_point(LEFT, CardSide::Bottom, (300., 400.));
        assert_eq!(curve.at(0.), (100., 100.));
        assert_eq!(curve.at(1.), (300., 400. - ARROW.0));
    }

    #[test]
    fn all_of_a_curve_is_in_its_bounds() {
        for to in [RIGHT, Area::new(-900., 20., 200., 100.), LEFT] {
            let curve = Curve::between(LEFT, to, false);
            let bounds = curve.bounds();
            assert!((0..=100).all(|n| bounds.contains(curve.at(n as f32 / 100.))));
        }
    }

    #[test]
    fn a_curve_is_found_close_to_it() {
        let curve = Curve::between(LEFT, RIGHT, false);
        let (x, y) = curve.middle();
        assert!(curve.passes((x, y), 1.));
        assert!(curve.passes((x + 4., y), 6.));
        assert!(!curve.passes((x + 40., y), 6.), "in its bounds, but off it");
        assert!(!curve.passes((x, y + 400.), 6.));
        assert!(curve.passes((201., 50.), 1.) && !curve.passes((190., 50.), 1.));
    }

    #[test]
    fn a_curve_can_be_drawn() {
        let place = |(x, y): Place| point(px(x), px(y));
        // Also between cards that touch each other, where the arrow is all there is.
        for to in [RIGHT, LEFT.moved_by((211., 0.)), LEFT] {
            let curve = Curve::between(LEFT, to, true);
            assert!(curve.line(px(2.), None, place).is_some());
            let dashed = curve.line(px(2.), Some(&[px(6.), px(4.)]), place);
            assert!(dashed.is_some());
            assert_eq!(curve.arrow_heads(place).count(), 2);
        }
    }

    /// Two thousand lines are more than anybody can overlook. Going through all of them
    /// for each move of the pointer takes so little that no index is needed.
    #[test]
    fn looking_through_all_lines_is_quick() {
        let curves: Vec<_> = (0..2_000)
            .map(|n| {
                let x = (n % 50) as f32 * 300.;
                let y = (n / 50) as f32 * 200.;
                Curve::between(LEFT.moved_by((x, y)), RIGHT.moved_by((x, y)), false)
            })
            .collect();
        let started = Instant::now();
        let looks = 100;
        let mut found = 0;
        for n in 0..looks {
            let place = (n as f32 * 97., n as f32 * 53.);
            found += curves
                .iter()
                .filter(|curve| curve.passes(place, 6.))
                .count();
        }
        let one = started.elapsed() / looks;
        assert!(found > 0);
        // Generous: this is a debug build, maybe on a busy machine.
        assert!(one.as_millis() < 50, "{one:?}");
    }
}
