//! Where to put cards that the user has not put anywhere.

use std::collections::{HashMap, HashSet, VecDeque};

use super::{Area, Card};
use crate::model::NoteId;

/// The space between a card and the ones it leads to, wide enough for a line with a
/// label.
const COLUMN_GAP: f32 = 110.;
/// The space between cards below each other.
const ROW_GAP: f32 = 30.;
/// The space between cards that have nothing to do with each other.
const PART_GAP: f32 = 70.;
/// Most cards below each other. The others go into another column next to it.
const MAX_ROWS: usize = 8;

/// `cards` at new places, so that `links` (from one note to another) lead from the left
/// to the right and nothing covers anything else. The first one is at `origin`.
///
/// What is linked, directly or over others, stays together. Cards without links come
/// after that, side by side.
pub fn arranged(cards: &[Card], links: &[(NoteId, NoteId)], (left, top): (f32, f32)) -> Vec<Card> {
    let index_of: HashMap<NoteId, usize> = cards
        .iter()
        .enumerate()
        .map(|(index, card)| (card.note, index))
        .collect();
    let mut leads_to = vec![Vec::new(); cards.len()];
    let mut linked = vec![Vec::new(); cards.len()];
    let mut known = HashSet::new();
    for (from, to) in links {
        if let (Some(&from), Some(&to)) = (index_of.get(from), index_of.get(to))
            && from != to
            && known.insert((from, to))
        {
            leads_to[from].push(to);
            linked[from].push(to);
            linked[to].push(from);
        }
    }

    let mut placed = cards.to_vec();
    let mut y = top;
    let (parts, single) = parts(&linked);
    for part in parts {
        let columns = columns(&part, &leads_to, &linked);
        y = place_columns(&mut placed, &columns, (left, y)) + PART_GAP;
    }
    place_side_by_side(&mut placed, &single, (left, y));
    placed
}

/// The cards that are linked with each other, and those that are linked with none.
fn parts(linked: &[Vec<usize>]) -> (Vec<Vec<usize>>, Vec<usize>) {
    let mut is_known = vec![false; linked.len()];
    let (mut parts, mut single) = (Vec::new(), Vec::new());
    for start in 0..linked.len() {
        if linked[start].is_empty() {
            single.push(start);
            continue;
        }
        if is_known[start] {
            continue;
        }
        is_known[start] = true;
        let mut part = vec![start];
        let mut next = 0;
        while let Some(&card) = part.get(next) {
            next += 1;
            for &other in &linked[card] {
                if !is_known[other] {
                    is_known[other] = true;
                    part.push(other);
                }
            }
        }
        part.sort_unstable();
        parts.push(part);
    }
    (parts, single)
}

/// The cards of a part from left to right: each one is further right than all that lead
/// to it. Where links go round in a circle, one of them has to go back.
fn columns(part: &[usize], leads_to: &[Vec<usize>], linked: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut waiting_for: HashMap<usize, usize> = part.iter().map(|card| (*card, 0)).collect();
    for card in part {
        for next in &leads_to[*card] {
            *waiting_for.entry(*next).or_default() += 1;
        }
    }
    let mut ready: VecDeque<usize> = part
        .iter()
        .copied()
        .filter(|card| waiting_for[card] == 0)
        .collect();
    let mut column_of: HashMap<usize, usize> = part.iter().map(|card| (*card, 0)).collect();
    let mut columns: Vec<Vec<usize>> = Vec::new();
    while !waiting_for.is_empty() {
        let card = ready.pop_front().unwrap_or_else(|| {
            // Only circles are left: one has to start, best the one that the fewest wait
            // for, and the first of those.
            let first = part.iter().filter_map(|card| {
                let count = waiting_for.get(card)?;
                Some((*count, *card))
            });
            first.min().map_or(part[0], |(_, card)| card)
        });
        if waiting_for.remove(&card).is_none() {
            continue;
        }
        let column = column_of[&card];
        if columns.len() <= column {
            columns.resize(column + 1, Vec::new());
        }
        columns[column].push(card);
        for next in &leads_to[card] {
            if let Some(count) = waiting_for.get_mut(next) {
                *count -= 1;
                if *count == 0 {
                    ready.push_back(*next);
                }
                let furthest = column_of.entry(*next).or_default();
                *furthest = (*furthest).max(column + 1);
            }
        }
    }
    // A circle can start further right than its first card, with nothing before it.
    columns.retain(|column| !column.is_empty());
    sort_columns(&mut columns, linked);
    columns
}

/// Puts each card about as high in its column as those it is linked with in the one
/// before, so that few lines cross.
fn sort_columns(columns: &mut [Vec<usize>], linked: &[Vec<usize>]) {
    for at in 1..columns.len() {
        let (before, after) = columns.split_at_mut(at);
        let height_of: HashMap<usize, f32> = before[at - 1]
            .iter()
            .enumerate()
            .map(|(row, card)| (*card, row as f32))
            .collect();
        let middle = |card: usize| {
            let heights: Vec<f32> = linked[card]
                .iter()
                .filter_map(|other| height_of.get(other).copied())
                .collect();
            if heights.is_empty() {
                f32::MAX
            } else {
                heights.iter().sum::<f32>() / heights.len() as f32
            }
        };
        after[0].sort_by(|a, b| middle(*a).total_cmp(&middle(*b)));
    }
}

/// Puts columns next to each other, each in the middle of the height of the highest one.
/// Returns how far down that goes.
fn place_columns(cards: &mut [Card], columns: &[Vec<usize>], (left, top): (f32, f32)) -> f32 {
    let columns: Vec<&[usize]> = columns
        .iter()
        .flat_map(|column| column.chunks(MAX_ROWS))
        .collect();
    let height_of = |column: &[usize], cards: &[Card]| {
        let heights = column.iter().map(|card| cards[*card].area.height);
        heights.sum::<f32>() + ROW_GAP * (column.len() - 1) as f32
    };
    let height = columns
        .iter()
        .map(|column| height_of(column, cards))
        .fold(0., f32::max);
    let mut x = left;
    for column in columns {
        let mut y = top + (height - height_of(column, cards)) / 2.;
        let mut width = 0f32;
        for card in column {
            let area = &mut cards[*card].area;
            (area.x, area.y) = (x, y);
            y += area.height + ROW_GAP;
            width = width.max(area.width);
        }
        x += width + COLUMN_GAP;
    }
    top + height
}

/// Puts cards into rows, about as many in each as there are rows.
fn place_side_by_side(cards: &mut [Card], indices: &[usize], (left, top): (f32, f32)) {
    let per_row = (indices.len() as f32).sqrt().ceil().max(1.) as usize;
    let mut y = top;
    for row in indices.chunks(per_row) {
        let mut x = left;
        let mut height = 0f32;
        for card in row {
            let area = &mut cards[*card].area;
            (area.x, area.y) = (x, y);
            x += area.width + ROW_GAP;
            height = height.max(area.height);
        }
        y += height + ROW_GAP;
    }
}

/// Where something of that size fits between what is `taken`, with some space around it:
/// as close to having its middle at `near` as possible.
pub fn free_place(taken: &[Area], (width, height): (f32, f32), near: (f32, f32)) -> Area {
    let at = |column: i32, row: i32| {
        Area::new(
            near.0 - width / 2. + column as f32 * (width + ROW_GAP) / 2.,
            near.1 - height / 2. + row as f32 * (height + ROW_GAP) / 2.,
            width,
            height,
        )
    };
    let is_free = |area: &Area| {
        let area = area.grown_by(ROW_GAP / 2.);
        !taken.iter().any(|other| area.overlaps(*other))
    };
    // Rings around `near`. Something free is outside of everything at the latest, and in
    // the ring after that.
    for ring in 0i32.. {
        let side = -ring..=ring;
        let places = side
            .clone()
            .flat_map(|column| side.clone().map(move |row| (column, row)))
            .filter(|(column, row)| column.abs().max(row.abs()) == ring)
            .map(|(column, row)| at(column, row))
            .filter(is_free);
        let distance = |area: &Area| {
            let (x, y) = area.center();
            (x - near.0).hypot(y - near.1)
        };
        // To the right and below is where one goes on, if it is as close as elsewhere.
        let best = places.min_by(|a, b| {
            distance(a)
                .total_cmp(&distance(b))
                .then(b.x.total_cmp(&a.x))
                .then(b.y.total_cmp(&a.y))
        });
        if let Some(best) = best {
            return best;
        }
    }
    unreachable!("there is no end to the rings")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cards(count: usize) -> Vec<Card> {
        (0..count)
            .map(|index| Card {
                note: NoteId::new(),
                area: Area::new(0., 0., 200. + index as f32, 100. + index as f32),
                ..
            })
            .collect()
    }

    /// `cards` arranged by links between them, given by their indices.
    fn arrange(cards: &[Card], links: &[(usize, usize)]) -> Vec<Area> {
        let links: Vec<_> = links
            .iter()
            .map(|(from, to)| (cards[*from].note, cards[*to].note))
            .collect();
        let placed = arranged(cards, &links, (10., 20.));
        for (before, after) in cards.iter().zip(&placed) {
            assert_eq!(before.note, after.note);
            assert_eq!(before.area.width, after.area.width);
        }
        let areas: Vec<_> = placed.iter().map(|card| card.area).collect();
        for (index, area) in areas.iter().enumerate() {
            let around = area.grown_by(ROW_GAP / 2. - 0.1);
            let covers = areas[index + 1..]
                .iter()
                .any(|other| around.overlaps(*other));
            assert!(!covers, "{index}: {areas:?}");
            assert!(area.x >= 10. && area.y >= 20., "{index}: {areas:?}");
        }
        areas
    }

    #[test]
    fn links_lead_from_left_to_right() {
        // 0 leads to 1 and 2, both of them to 3, and 0 to that one as well.
        let areas = arrange(&cards(4), &[(0, 1), (0, 2), (1, 3), (2, 3), (0, 3)]);
        assert!(areas[0].right() < areas[1].x && areas[1].right() < areas[3].x);
        assert_eq!(areas[1].x, areas[2].x);
        assert!(areas[1].bottom() < areas[2].y);
        // Each column is in the middle of the highest one.
        let middle = areas[1].joined(areas[2]).center().1;
        for area in [areas[0], areas[3]] {
            assert!((area.center().1 - middle).abs() < 0.1);
        }
    }

    #[test]
    fn links_can_go_round_in_circles() {
        let areas = arrange(&cards(3), &[(0, 1), (1, 2), (2, 0), (1, 1)]);
        assert!(areas[0].x < areas[1].x && areas[1].x < areas[2].x);
        let areas = arrange(&cards(2), &[(0, 1), (1, 0), (0, 1)]);
        assert!(areas[0].x < areas[1].x);
        // Something leads into a circle, and out of it.
        let areas = arrange(&cards(5), &[(3, 1), (1, 2), (2, 1), (2, 4)]);
        assert!(areas[3].x < areas[1].x && areas[2].x < areas[4].x);
    }

    #[test]
    fn what_is_not_linked_stays_apart() {
        let areas = arrange(&cards(8), &[(1, 0), (4, 5)]);
        assert!(areas[1].x < areas[0].x, "it leads to the first one");
        assert!(areas[0].bottom() < areas[4].y, "another part is below");
        let below = areas[4].bottom();
        for single in [2, 3, 6, 7] {
            assert!(areas[single].y > below);
        }
        assert_eq!(areas[2].y, areas[3].y, "two rows of two");
        assert_eq!(areas[2].x, areas[6].x);

        assert_eq!(arrange(&[], &[]), []);
        let alone = arrange(&cards(1), &[]);
        assert_eq!((alone[0].x, alone[0].y), (10., 20.));
    }

    #[test]
    fn many_links_of_one_note_make_several_columns() {
        let links: Vec<_> = (1..=20).map(|other| (0, other)).collect();
        let areas = arrange(&cards(21), &links);
        let columns: HashSet<_> = areas.iter().map(|area| area.x as i32).collect();
        assert_eq!(columns.len(), 1 + 3);
    }

    #[test]
    fn few_lines_cross() {
        // 0 and 1 lead to nothing in common, but the ones they lead to come in the
        // other order.
        let areas = arrange(&cards(5), &[(0, 3), (1, 2), (0, 4), (1, 4)]);
        assert!(areas[0].y < areas[1].y);
        assert!(areas[3].y < areas[4].y && areas[4].y < areas[2].y);
    }

    #[test]
    fn a_new_card_goes_next_to_the_others() {
        let size = (200., 100.);
        let first = free_place(&[], size, (0., 0.));
        assert_eq!(first, Area::new(-100., -50., 200., 100.));
        let mut taken = vec![first];
        for _ in 0..60 {
            let next = free_place(&taken, size, (0., 0.));
            let around = next.grown_by(ROW_GAP / 2.);
            assert!(!taken.iter().any(|area| around.overlaps(*area)));
            taken.push(next);
        }
        // The closest places are taken first: above and below, which is less far.
        assert_eq!(taken[1].center(), (0., 130.));
        assert_eq!(taken[2].center(), (0., -130.));
        let around = Area::around(taken).expect("some");
        assert!(
            around.width < 2_600. && around.height < 1_500.,
            "{around:?}"
        );
    }
}
