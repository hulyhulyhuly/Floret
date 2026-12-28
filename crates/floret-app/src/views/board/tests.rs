//! What the board does under the pointer and with keys, in a real window.

use floret_core::boards::{
    Area, Board, CARD_SIZE, Camera, Card, CardSide, MAX_ZOOM, MIN_ITEM_SIZE, MIN_ZOOM,
};
use floret_core::groups::GroupLayout;
use floret_core::storage::DeleteMode;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::text::CaretAffinity;
use gpui_kit::{
    AppContext as _, Bounds, ClipboardItem, Image, ImageFormat, Modifiers, MouseButton,
    MouseDownEvent, Pixels, TestAppContext, VisualTestContext, point,
};

use super::GRID;
use super::cards::{MAX_SMALL_TEXTS, MIN_TILE_ZOOM};
use super::scene::Selection;
use super::testing::{Shown, card_at};
use crate::actions::{CloseNoteBesideBoard, TogglePinNote};
use crate::open_board::HistoryStep;
use crate::test_app::{bounds, close, drop_files, press};

const NONE: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: false,
    platform: false,
    function: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..NONE
};
/// Places for three cards with nothing on top of each other: the first two next to each
/// other, the third one below the first.
const PLACES: [(f32, f32); 3] = [(0., 0.), (400., 0.), (0., 300.)];
/// A place on the title of a card, from its upper left corner.
const TITLE: (f32, f32) = (100., 14.);

fn on_title(card: Area) -> (f32, f32) {
    (card.x + TITLE.0, card.y + TITLE.1)
}

fn has_dialog(shown: &Shown, cx: &mut TestAppContext) -> bool {
    cx.update_window(shown.window, |_, window, cx| window.has_active_dialog(cx))
        .expect("the window is open")
}

fn note_count(shown: &Shown, cx: &TestAppContext) -> usize {
    let state = &shown.app.state;
    state.read_with(cx, |state, _| state.visible_notes().count())
}

// ----- Moving things ---------------------------------------------------------

#[gpui_kit::test]
fn a_card_goes_where_it_is_dragged(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    let from = on_title(shown.area(0, cx));
    shown.press(from, NONE, cx);
    shown.pull((from.0 + 60., from.1 + 60.), NONE, cx);
    shown.pull((from.0 + 103., from.1 + 47.), NONE, cx);
    assert_eq!(shown.area(0, cx), card_at((0., 0.)), "still being dragged");
    let seen = |cx: &mut TestAppContext| {
        let note = shown.app.notes[0];
        shown
            .view(cx)
            .read_with(cx, |view, _| view.scene.card(note).expect("a card"))
    };
    assert_eq!(seen(cx), card_at((100., 50.)), "on the grid");

    shown.release((from.0 + 103., from.1 + 47.), cx);
    assert_eq!(shown.area(0, cx), card_at((100., 50.)));
    assert_eq!(shown.area(1, cx), card_at((400., 0.)), "left alone");
    let id = shown.board(cx).id;
    let stored = shown.app.other_process().board(id).expect("on the disk");
    let card = stored.card(shown.app.notes[0]).expect("a card");
    assert_eq!(card.area, card_at((100., 50.)));

    shown.keys("secondary-z", cx);
    assert_eq!(shown.area(0, cx), card_at((0., 0.)));
    assert_eq!(seen(cx), card_at((0., 0.)));
    shown.keys("secondary-shift-z", cx);
    assert_eq!(shown.area(0, cx), card_at((100., 50.)));
}

#[gpui_kit::test]
fn alt_lets_a_card_go_between_the_points_of_the_grid(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    let (x, y) = on_title(shown.area(0, cx));
    shown.drag((x, y), (x + 63., y + 24.), Modifiers::alt(), cx);
    assert_eq!(shown.area(0, cx), card_at((63., 24.)));
}

#[gpui_kit::test]
fn a_click_moves_nothing(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    let (x, y) = on_title(shown.area(0, cx));
    shown.press((x, y), NONE, cx);
    shown.pull((x + 2., y + 1.), NONE, cx);
    shown.release((x + 2., y + 1.), cx);
    assert_eq!(shown.area(0, cx), card_at((0., 0.)));
    // It makes the note the one that the list marks and the shortcuts are about.
    let active = shown
        .app
        .state
        .read_with(cx, |state, _| state.active_note_id());
    assert_eq!(active, Some(shown.app.notes[0]));
}

#[gpui_kit::test]
fn escape_takes_back_what_is_being_dragged(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    let before = shown.board(cx);
    let (x, y) = on_title(shown.area(0, cx));
    shown.press((x, y), NONE, cx);
    shown.pull((x + 80., y + 80.), NONE, cx);
    shown.keys("escape", cx);
    let seen = shown
        .view(cx)
        .read_with(cx, |view, _| view.scene.card(shown.app.notes[0]));
    assert_eq!(seen, Some(card_at((0., 0.))));
    shown.pull((x + 90., y + 90.), NONE, cx);
    shown.release((x + 90., y + 90.), cx);
    assert_eq!(shown.board(cx), before);
}

#[gpui_kit::test]
fn a_card_that_cannot_be_stored_goes_back(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    shown.app.refuse_saves(true, cx);
    let (x, y) = on_title(shown.area(0, cx));
    shown.drag((x, y), (x + 80., y + 80.), NONE, cx);
    let seen = shown
        .view(cx)
        .read_with(cx, |view, _| view.scene.card(shown.app.notes[0]));
    assert_eq!(seen, Some(card_at((0., 0.))));
}

#[gpui_kit::test]
fn several_cards_go_together(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two", "three"], &PLACES, cx);
    shown.click(on_title(shown.area(0, cx)), NONE, cx);
    shown.click(on_title(shown.area(1, cx)), SHIFT, cx);
    let (x, y) = on_title(shown.area(1, cx));
    shown.drag((x, y), (x, y + 50.), NONE, cx);
    assert_eq!(shown.area(0, cx), card_at((0., 50.)));
    assert_eq!(shown.area(1, cx), card_at((400., 50.)));
    assert_eq!(shown.area(2, cx), card_at((0., 300.)));

    // Both of them are one step.
    shown.keys("secondary-z", cx);
    assert_eq!(shown.area(0, cx), card_at((0., 0.)));
    assert_eq!(shown.area(1, cx), card_at((400., 0.)));

    // A click on one of them selects just that one.
    shown.click(on_title(shown.area(1, cx)), NONE, cx);
    let selection = shown
        .view(cx)
        .read_with(cx, |view, _| view.selection.clone());
    assert_eq!(selection, Selection::of_card(shown.app.notes[1]));
}

#[gpui_kit::test]
fn shift_draws_an_area_that_selects(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two", "three"], &PLACES, cx);
    shown.press((-20., -20.), SHIFT, cx);
    shown.pull((100., 100.), SHIFT, cx);
    shown.pull((300., 500.), SHIFT, cx);
    shown.release((300., 500.), cx);
    let selected = |cx: &mut TestAppContext| {
        let view = shown.view(cx);
        view.read_with(cx, |view, _| view.selection.cards.clone())
    };
    let notes = &shown.app.notes;
    assert_eq!(selected(cx), [notes[0], notes[2]], "all of them is in it");
    shown.keys("secondary-a", cx);
    assert_eq!(selected(cx).len(), 3);
    shown.keys("escape", cx);
    assert_eq!(selected(cx), []);
}

#[gpui_kit::test]
fn a_frame_takes_along_what_is_in_it(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &[(20., 60.), (400., 60.)], cx);
    let area = Area::new(0., 0., 300., 260.);
    let frame = shown.change(|board| board.add_frame("Plan", area).expect("room"), cx);
    shown.drag((100., 15.), (100., 65.), NONE, cx);
    let place = |cx: &TestAppContext| shown.board(cx).frame(frame).expect("there").area;
    assert_eq!(place(cx), area.moved_by((0., 50.)));
    assert_eq!(shown.area(0, cx), card_at((20., 110.)));
    assert_eq!(shown.area(1, cx), card_at((400., 60.)));

    // Its corner changes the size, and what is in it stays.
    let (right, bottom) = (place(cx).right() - 5., place(cx).bottom() - 5.);
    shown.drag((right, bottom), (right + 50., bottom + 30.), NONE, cx);
    assert_eq!((place(cx).width, place(cx).height), (350., 290.));
    assert_eq!(shown.area(0, cx), card_at((20., 110.)));

    // It goes, and the cards stay.
    shown.keys("delete", cx);
    assert!(shown.board(cx).frames().is_empty());
    assert_eq!(shown.board(cx).cards().len(), 2);
}

#[gpui_kit::test]
fn a_card_gets_another_size_by_its_corner(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    let corner = (CARD_SIZE.0 - 4., CARD_SIZE.1 - 4.);
    shown.drag(corner, (corner.0 + 41., corner.1 - 38.), NONE, cx);
    let area = Area::new(0., 0., CARD_SIZE.0 + 40., CARD_SIZE.1 - 40.);
    assert_eq!(shown.area(0, cx), area);
    let corner = (area.width - 4., area.height - 4.);
    shown.drag(corner, (-200., -200.), NONE, cx);
    let (width, height) = MIN_ITEM_SIZE;
    assert_eq!(shown.area(0, cx), Area::new(0., 0., width, height));
}

// ----- Cards as large as their notes -----------------------------------------

/// Double-clicks the lower right corner of a card, with so little zoom that it is in sight.
fn double_click_corner(shown: &Shown, index: usize, cx: &mut TestAppContext) {
    look_at(shown, index, MIN_TILE_ZOOM, cx);
    let card = shown.area(index, cx);
    shown.double_click((card.right() - 4., card.bottom() - 4.), cx);
    shown.rest(cx);
}

/// Shows the upper left corner of a card, at a zoom.
fn look_at(shown: &Shown, index: usize, zoom: f32, cx: &mut TestAppContext) {
    let Area { x, y, .. } = shown.area(index, cx);
    let camera = Camera { x, y, zoom, .. };
    shown.call(|view, _, cx| view.look_at(camera, cx), cx);
}

/// Where a card is in the window, and all of its text, if it has any.
fn card_and_text(
    shown: &Shown,
    index: usize,
    cx: &mut TestAppContext,
) -> (Bounds<Pixels>, Option<Bounds<Pixels>>) {
    let id = shown.app.notes[index];
    let mut bounds_of = |name: String| bounds(shown.window, name.leak(), cx);
    let card = bounds_of(format!("card-{id}")).expect("in sight");
    (card, bounds_of(format!("card-text-{id}")))
}

/// Whether nothing of a note is cut off on its card, at any zoom that it can be read at.
fn shows_everything(shown: &Shown, index: usize, cx: &mut TestAppContext) -> bool {
    [MIN_TILE_ZOOM, 0.6, 0.75, 0.9, 1., 1.3, MAX_ZOOM]
        .into_iter()
        .all(|zoom| {
            look_at(shown, index, zoom, cx);
            let (card, text) = card_and_text(shown, index, cx);
            text.expect("a text").bottom() <= card.bottom()
        })
}

#[gpui_kit::test]
fn a_double_click_on_its_corner_makes_a_card_as_large_as_its_note(cx: &mut TestAppContext) {
    let long = format!("# Long\n\n{}", "- a point\n".repeat(30));
    let shown = Shown::start(&[&long, "# Short\n\nA line."], &PLACES, cx);
    let before = shown.area(0, cx);
    assert!(!shows_everything(&shown, 0, cx));
    double_click_corner(&shown, 0, cx);
    let after = shown.area(0, cx);
    assert!(shows_everything(&shown, 0, cx));
    assert!(after.height > 3. * before.height, "{after:?}");
    assert_eq!(after.width, before.width, "wide enough already");

    // Another one brings the earlier size back.
    double_click_corner(&shown, 0, cx);
    assert_eq!(shown.area(0, cx), before);
    for area in [after, before] {
        shown.keys("secondary-z", cx);
        assert_eq!(shown.area(0, cx), area);
    }

    // It takes away room that a note does not need, too.
    double_click_corner(&shown, 1, cx);
    let small = shown.area(1, cx);
    assert!(small.height < CARD_SIZE.1 / 2., "{small:?}");
    assert!(shows_everything(&shown, 1, cx));
}

#[gpui_kit::test]
fn a_card_gets_as_wide_as_the_lines_of_its_note(cx: &mut TestAppContext) {
    let line = "A line that is a bit longer than a card is wide";
    let table = "| One | Two |\n|---|---|\n| some words | and quite a few more here |\n";
    // So long that `TextView` reads it on another thread.
    let prose = "A lot to read. ".repeat(400);
    let bodies = [line, table, &prose].map(|text| format!("# A\n\n{text}"));
    let shown = Shown::start(&bodies.each_ref().map(String::as_str), &PLACES, cx);
    let mut fitted_width = |index| {
        double_click_corner(&shown, index, cx);
        assert!(shows_everything(&shown, index, cx), "{index}");
        shown.area(index, cx).width
    };
    let [line, table, prose] = [0, 1, 2].map(&mut fitted_width);
    assert!(CARD_SIZE.0 < line && line < prose, "{line}");
    assert!(CARD_SIZE.0 < table && table < prose, "{table}");
    // Nobody likes to read lines that are longer than that.
    assert!((700. ..800.).contains(&prose), "{prose}");

    // One that has been made wider stays that wide.
    let wide = Area::new(0., 300., 1_000., 100.);
    shown.change(|board| board.resize_card(shown.app.notes[2], wide), cx);
    double_click_corner(&shown, 2, cx);
    let area = shown.area(2, cx);
    assert!(
        area.width == wide.width && area.height > wide.height,
        "{area:?}"
    );
    assert!(shows_everything(&shown, 2, cx));
}

#[gpui_kit::test]
fn a_card_goes_back_to_the_size_that_somebody_gave_it(cx: &mut TestAppContext) {
    let long = "A line\n\n".repeat(20);
    let shown = Shown::start(&[&long], &PLACES, cx);
    double_click_corner(&shown, 0, cx);
    let whole = shown.area(0, cx);
    let corner = (whole.right() - 4., whole.bottom() - 4.);
    shown.drag(corner, (corner.0 + 50., corner.1 - 100.), NONE, cx);
    let given = shown.area(0, cx);
    assert_eq!(given.height, whole.height - 100.);
    double_click_corner(&shown, 0, cx);
    assert_eq!(
        shown.area(0, cx),
        Area {
            height: whole.height,
            ..given
        }
    );
    double_click_corner(&shown, 0, cx);
    assert_eq!(shown.area(0, cx), given);

    // It remembers that also after it was closed.
    double_click_corner(&shown, 0, cx);
    close(shown.window, cx);
    let shown = shown.in_window_again(cx);
    assert_eq!(shown.area(0, cx).height, whole.height);
    double_click_corner(&shown, 0, cx);
    assert_eq!(shown.area(0, cx), given);
}

#[gpui_kit::test]
fn several_cards_become_as_large_as_their_notes_at_once(cx: &mut TestAppContext) {
    let long = |count| "A line\n\n".repeat(count);
    let shown = Shown::start(&[&long(20), &long(30)], &PLACES, cx);
    let notes = shown.app.notes.clone();
    let heights = |cx: &TestAppContext| [0, 1].map(|index| shown.area(index, cx).height);
    let toggle = |cx: &mut TestAppContext| {
        shown.call(|view, _, cx| view.toggle_whole_cards(&notes, cx), cx);
        shown.rest(cx);
    };
    let before = heights(cx);
    toggle(cx);
    let whole = heights(cx);
    assert!(before[0] < whole[0] && whole[0] < whole[1], "{whole:?}");
    assert!(
        [0, 1]
            .into_iter()
            .all(|ix| shows_everything(&shown, ix, cx))
    );

    // One of them has another size again, so both of them get as large as their notes.
    double_click_corner(&shown, 0, cx);
    toggle(cx);
    assert_eq!(heights(cx), whole);
    toggle(cx);
    assert_eq!(heights(cx), before);
    shown.keys("secondary-z", cx);
    assert_eq!(heights(cx), whole, "one step for both of them");
}

#[gpui_kit::test]
fn a_card_that_shows_all_of_its_note_gets_higher_and_lower_with_that(cx: &mut TestAppContext) {
    let text = |count| format!("# A\n\n{}", "A line\n\n".repeat(count));
    let shown = Shown::start(&[&text(20), &text(20)], &PLACES, cx);
    double_click_corner(&shown, 0, cx);
    let stored = shown.board(cx);
    let height = |index: usize, cx: &mut TestAppContext| {
        let view = shown.view(cx);
        let note = shown.app.notes[index];
        view.read_with(cx, |view, _| view.scene.card(note).expect("a card").height)
    };
    let before = height(0, cx);
    let mut heights = Vec::new();
    // Near and from far away.
    for (count, zoom) in [(40, 1.), (3, 0.3), (20, 0.8)] {
        look_at(&shown, 0, zoom, cx);
        for note in &shown.app.notes[..2] {
            shown.app.edit_elsewhere(*note, &text(count), cx);
        }
        shown.rest(cx);
        assert!(shows_everything(&shown, 0, cx), "{count}");
        heights.push(height(0, cx));
    }
    let [higher, lower, back] = heights[..] else {
        unreachable!("three texts");
    };
    assert!(higher > 1.5 * before && lower < before / 2.);
    assert_eq!(back, before);
    assert_eq!(height(1, cx), CARD_SIZE.1, "nobody has asked for that");
    // Nothing has been done to the board, and there is nothing to take back.
    assert_eq!(shown.board(cx).layout(), stored.layout());

    // Wherever it is put, it still does.
    shown.app.edit_elsewhere(shown.app.notes[0], &text(10), cx);
    let (x, y) = on_title(shown.area(0, cx));
    look_at(&shown, 0, 1., cx);
    shown.drag((x, y), (x + 50., y), NONE, cx);
    assert_eq!(shown.area(0, cx).height, height(0, cx));
    shown.app.edit_elsewhere(shown.app.notes[0], &text(20), cx);
    assert_eq!(height(0, cx), before);
    // Going back to where it was leaves it as high as it is.
    shown.keys("secondary-z", cx);
    assert_eq!(height(0, cx), before);
}

#[gpui_kit::test]
fn a_card_shows_its_text_as_long_as_that_can_be_seen(cx: &mut TestAppContext) {
    let shown = Shown::start(&["# One\n\nText"; MAX_SMALL_TEXTS + 1], &PLACES, cx);
    let mut has_text = |zoom| {
        look_at(&shown, 0, zoom, cx);
        card_and_text(&shown, 0, cx).1.is_some()
    };
    assert!(has_text(1.) && has_text(MIN_TILE_ZOOM) && has_text(0.3));
    assert!(!has_text(MIN_ZOOM), "too small for anybody");

    // That would take too long with very many of them.
    let more = shown.app.notes.iter().map(|note| Card {
        note: *note,
        area: card_at((3_000., 0.)),
        ..
    });
    shown.change(|board| board.add_cards(more).expect("room"), cx);
    let mut has_text = |zoom| {
        look_at(&shown, 0, zoom, cx);
        card_and_text(&shown, 0, cx).1.is_some()
    };
    assert!(has_text(MIN_TILE_ZOOM) && !has_text(0.3));
}

// ----- What is in the text of a card -----------------------------------------

/// Where a word in the text of a card is on the board.
fn place_on_card(shown: &Shown, index: usize, word: &str, cx: &mut TestAppContext) -> (f32, f32) {
    place_of_letter(shown, index, word, word.len() / 2, cx)
}

/// Where the heading of a section in the text of a card is on the board.
fn heading_on_card(
    shown: &Shown,
    index: usize,
    title: &str,
    cx: &mut TestAppContext,
) -> (f32, f32) {
    let (x, y) = place_of_letter(shown, index, &format!("[{title}]("), 0, cx);
    (x + 5., y)
}

fn place_of_letter(
    shown: &Shown,
    index: usize,
    word: &str,
    letter: usize,
    cx: &mut TestAppContext,
) -> (f32, f32) {
    let note = shown.app.notes[index];
    shown.view(cx).read_with(cx, |view, cx| {
        let text = view.cards[&note].view().expect("a text").read(cx);
        let at = text.rendered_text().source().find(word);
        let at = at.expect("in the text") + letter;
        let place = text.bounds_for_source_offset(at, CaretAffinity::Downstream);
        view.viewport(cx).to_board(place.expect("drawn").center())
    })
}

#[gpui_kit::test]
fn a_section_on_a_card_opens_with_a_click(cx: &mut TestAppContext) {
    let body = "# Plan\n\n<details>\n<summary>More</summary>\n\n- [ ] first\n- [ ] second\n\n\
                </details>\n\n- [ ] third\n";
    let shown = Shown::start(&[body], &PLACES, cx);
    let note = shown.app.notes[0];
    look_at(&shown, 0, 1., cx);
    // One that shows all of the note grows with it.
    shown.view(cx).update(cx, |view, cx| {
        view.toggle_whole_cards(&[note], cx);
    });
    cx.run_until_parked();
    let height = |cx: &mut TestAppContext| {
        shown.view(cx).read_with(cx, |view, _| {
            view.scene.card(note).expect("on the board").height
        })
    };
    let shows = |word: &str, cx: &mut TestAppContext| {
        shown.view(cx).read_with(cx, |view, cx| {
            let text = view.cards[&note].view().expect("a text").read(cx);
            text.rendered_text().as_str().contains(word)
        })
    };
    let closed = height(cx);
    let heading = heading_on_card(&shown, 0, "More", cx);
    shown.click(heading, NONE, cx);
    assert!(shows("second", cx));
    assert!(height(cx) > closed + 30., "{} {closed}", height(cx));
    // The boxes are those of the note, and not only of what was shown first.
    let (x, y) = place_on_card(&shown, 0, "second", cx);
    shown.click((x - CHECKBOX, y), NONE, cx);
    let ticked = body.replace("[ ] second", "[x] second");
    assert_eq!(shown.app.body_on_disk(note), ticked);
    let heading = heading_on_card(&shown, 0, "More", cx);
    shown.click(heading, NONE, cx);
    assert!(!shows("second", cx) && shows("third", cx));
    assert!((height(cx) - closed).abs() < 1., "{} {closed}", height(cx));
    assert_eq!(shown.app.body_on_disk(note), ticked);
}

/// How far a checkbox is left of the middle of the word "second", which comes after it.
const CHECKBOX: f32 = 40.;

#[gpui_kit::test]
fn a_box_on_a_card_can_be_ticked(cx: &mut TestAppContext) {
    let body = "# Plan\n\n- [ ] first\n- [ ] second\n";
    let shown = Shown::start(&[body], &PLACES, cx);
    let on_disk = || shown.app.body_on_disk(shown.app.notes[0]);
    let ticked = body.replace("[ ] second", "[x] second");
    for zoom in [1., MIN_TILE_ZOOM] {
        look_at(&shown, 0, zoom, cx);
        let before = shown.sight(cx);
        let (x, y) = place_on_card(&shown, 0, "second", cx);
        let checkbox = (x - CHECKBOX, y);
        shown.click(checkbox, NONE, cx);
        assert_eq!(on_disk(), ticked, "{zoom}");
        // The words next to it only select the card.
        shown.click((x, y), NONE, cx);
        assert_eq!(on_disk(), ticked);
        // Twice in a row is two clicks, and does not open the note.
        shown.double_click(checkbox, cx);
        assert_eq!(on_disk(), ticked);
        assert_eq!(shown.sight(cx), before, "no note beside");
        shown.click(checkbox, NONE, cx);
        assert_eq!(on_disk(), body);
    }
    // Whoever takes hold of it there moves the card.
    look_at(&shown, 0, 1., cx);
    let (x, y) = place_on_card(&shown, 0, "second", cx);
    let checkbox = (x - CHECKBOX, y);
    shown.drag(checkbox, (checkbox.0 + 100., y), NONE, cx);
    assert_eq!(on_disk(), body);
    assert_eq!(shown.area(0, cx), card_at((100., 0.)));
}

#[gpui_kit::test]
fn links_on_a_card_lead_somewhere(cx: &mut TestAppContext) {
    let bodies = [
        "# One\n\nSee [[Two]] and [web](https://example.com).",
        "# Two",
        "# Three",
    ];
    let shown = Shown::start(&bodies, &[(0., 0.), (3_000., 2_000.)], cx);
    let link = place_on_card(&shown, 0, "Two", cx);
    let before = shown.sight(cx);
    // The board goes on to the other card, and the second click hits something else there.
    shown.double_click(link, cx);
    let selected = shown.view(cx).read_with(cx, |view, _| view.single_card());
    assert_eq!(selected, Some(shown.app.notes[1]));
    assert!(shown.sight(cx).encloses(shown.area(1, cx)));
    assert_eq!(note_count(&shown, cx), 3, "it wrote no new note");

    look_at(&shown, 0, 1., cx);
    let web = place_on_card(&shown, 0, "web", cx);
    shown.click(web, NONE, cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com"));
    // Next to it there is nothing but the card.
    shown.click((web.0 + 60., web.1), NONE, cx);
    assert!(shown.sight(cx).width >= before.width - 1.);

    // A note without a card is shown beside the board.
    let text = "# One\n\nSee [[Three]].";
    shown.app.edit_elsewhere(shown.app.notes[0], text, cx);
    let link = place_on_card(&shown, 0, "Three", cx);
    shown.click(link, NONE, cx);
    assert!(shown.sight(cx).width < before.width);
}

// ----- With keys -------------------------------------------------------------

#[gpui_kit::test]
fn arrow_keys_move_what_is_selected(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    shown.click(on_title(shown.area(0, cx)), NONE, cx);
    shown.keys("right right down", cx);
    assert_eq!(shown.area(0, cx), card_at((0., 0.)), "until the keys rest");
    shown.rest(cx);
    assert_eq!(shown.area(0, cx), card_at((20., 10.)));
    shown.keys("shift-down", cx);
    // Anything else that is done stores it first.
    shown.keys("secondary-z", cx);
    assert_eq!(shown.area(0, cx), card_at((20., 10.)));
    shown.keys("secondary-z", cx);
    assert_eq!(
        shown.area(0, cx),
        card_at((0., 0.)),
        "all of it in one step"
    );

    // With nothing selected, the board itself moves.
    shown.keys("escape", cx);
    let before = shown.sight(cx);
    shown.keys("right", cx);
    assert!(shown.sight(cx).x > before.x);
    assert_eq!(shown.area(0, cx), card_at((0., 0.)));
}

#[gpui_kit::test]
fn tab_goes_from_card_to_card(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two", "three"], &PLACES, cx);
    let selected = |cx: &mut TestAppContext| {
        let note = shown.view(cx).read_with(cx, |view, _| view.single_card());
        let index = shown.app.notes.iter().position(|id| Some(*id) == note);
        index.expect("one card is selected")
    };
    let mut seen = Vec::new();
    for _ in 0..4 {
        shown.keys("tab", cx);
        seen.push(selected(cx));
    }
    assert_eq!(seen, [0, 1, 2, 0]);
    shown.keys("shift-tab", cx);
    assert_eq!(selected(cx), 2);
}

// ----- Links -----------------------------------------------------------------

#[gpui_kit::test]
fn dragging_from_a_dot_links_two_notes(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    let dot = CardSide::Right.middle_of(shown.area(0, cx));
    let target = shown.area(1, cx).center();
    shown.drag(dot, target, NONE, cx);
    assert!(shown.links(0, 1, cx) && !shown.links(1, 0, cx));
    assert_eq!(shown.area(0, cx), card_at((0., 0.)), "the card stays");
    // The same way again is not the way to remove it.
    shown.drag(dot, target, NONE, cx);
    assert!(shown.links(0, 1, cx));
    // Back to where it came from: nothing.
    shown.drag(dot, shown.area(0, cx).center(), NONE, cx);
    assert_eq!(note_count(&shown, cx), 2);
}

#[gpui_kit::test]
fn a_line_dragged_to_an_empty_place_writes_a_linked_note(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    let dot = CardSide::Bottom.middle_of(shown.area(0, cx));
    shown.drag(dot, (130., 300.), NONE, cx);
    let board = shown.board(cx);
    let new = board.cards().last().expect("a new card");
    assert_eq!(
        new.area,
        card_at((0., 300.)),
        "it begins where the line ends"
    );
    let source = shown.app.notes[0];
    let state = shown.app.state.clone();
    assert!(state.read_with(cx, |state, _| state.links_to(source, new.note)));
    // It can be written right away.
    cx.simulate_input(shown.window, "Fresh");
    close(shown.window, cx);
    assert_eq!(shown.app.body_on_disk(new.note), "Fresh");
}

#[gpui_kit::test]
fn a_double_click_writes_a_note_or_edits_one(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    shown.double_click((130., 400.), cx);
    assert_eq!(shown.board(cx).cards().len(), 3);
    assert_eq!(note_count(&shown, cx), 3);
    let new = shown.board(cx).cards()[2];
    assert_eq!(new.area.center(), (130., 400.));

    shown.double_click(on_title(shown.area(0, cx)), cx);
    assert_eq!(shown.board(cx).cards().len(), 3);
    cx.simulate_input(shown.window, "The ");
    close(shown.window, cx);
    assert_eq!(shown.app.body_on_disk(shown.app.notes[0]), "The one");
}

#[gpui_kit::test]
fn delete_takes_a_card_off_and_keeps_its_note(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    shown.click(on_title(shown.area(0, cx)), NONE, cx);
    shown.keys("delete", cx);
    assert_eq!(shown.board(cx).cards().len(), 1);
    assert_eq!(shown.app.body_on_disk(shown.app.notes[0]), "one");
    shown.keys("secondary-z", cx);
    assert_eq!(shown.area(0, cx), card_at((0., 0.)));
}

#[gpui_kit::test]
fn delete_removes_a_link_unless_the_text_has_it(cx: &mut TestAppContext) {
    let shown = Shown::start(&["# One", "see [[One]]", "three"], &PLACES, cx);
    shown.call(
        |view, _, cx| {
            let notes = shown.app.notes.clone();
            view.link(notes[0], notes[2], cx);
        },
        cx,
    );
    assert!(shown.links(0, 2, cx) && shown.links(1, 0, cx));
    // The lines go straight down, and straight to the left.
    let (below, beside) = ((CARD_SIZE.0 / 2., 240.), (330., CARD_SIZE.1 / 2.));
    shown.click(below, NONE, cx);
    shown.keys("delete", cx);
    assert!(!shown.links(0, 2, cx));
    shown.click(beside, NONE, cx);
    shown.keys("delete", cx);
    assert!(shown.links(1, 0, cx), "only an edit removes that");
    assert_eq!(shown.board(cx).cards().len(), 3);
}

#[gpui_kit::test]
fn undo_also_takes_links_back(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    let notes = shown.app.notes.clone();
    let (x, y) = on_title(shown.area(1, cx));
    shown.drag((x, y), (x + 100., y), NONE, cx);
    let dot = CardSide::Right.middle_of(shown.area(0, cx));
    shown.drag(dot, shown.area(1, cx).center(), NONE, cx);
    shown.call(|view, _, cx| view.link(notes[1], notes[0], cx), cx);
    // Both ways are one line, which is removed as a whole, and comes back as one.
    let line = (430., CARD_SIZE.1 / 2.);
    shown.click(line, NONE, cx);
    shown.keys("delete", cx);
    assert!(!shown.links(0, 1, cx) && !shown.links(1, 0, cx));
    shown.keys("secondary-z", cx);
    assert!(shown.links(0, 1, cx) && shown.links(1, 0, cx));

    shown.keys("secondary-z", cx);
    assert!(shown.links(0, 1, cx) && !shown.links(1, 0, cx));
    shown.keys("secondary-z", cx);
    assert!(!shown.links(0, 1, cx));
    assert_eq!(shown.area(1, cx), card_at((500., 0.)), "that was before");
    shown.keys("secondary-shift-z", cx);
    assert!(shown.links(0, 1, cx) && !shown.links(1, 0, cx));
}

#[gpui_kit::test]
fn a_linked_note_goes_from_the_board_together_with_its_line(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    let dot = CardSide::Right.middle_of(shown.area(0, cx));
    shown.drag(dot, (500., 90.), NONE, cx);
    let counts = |cx: &mut TestAppContext| shown.view(cx).read_with(cx, |view, _| view.counts());
    assert_eq!(counts(cx), (2, 1));
    shown.keys("escape", cx);
    shown.call(|view, _, cx| view.step(HistoryStep::Undo, cx), cx);
    assert_eq!(counts(cx), (1, 0));
    assert_eq!(note_count(&shown, cx), 2, "only the board is as it was");
    shown.call(|view, _, cx| view.step(HistoryStep::Redo, cx), cx);
    assert_eq!(counts(cx), (2, 1));
}

#[gpui_kit::test]
fn a_link_gets_a_label(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    let notes = shown.app.notes.clone();
    shown.call(|view, _, cx| view.link(notes[0], notes[1], cx), cx);
    shown.double_click((330., CARD_SIZE.1 / 2.), cx);
    assert!(has_dialog(&shown, cx));
    cx.simulate_input(shown.window, "then");
    shown.keys("enter", cx);
    assert!(!has_dialog(&shown, cx));
    let label = |cx: &mut TestAppContext| {
        let view = shown.view(cx);
        view.read_with(cx, |view, _| view.scene.lines[0].link.label.clone())
    };
    assert_eq!(label(cx).as_deref(), Some("then"));
}

// ----- What is in sight ------------------------------------------------------

#[gpui_kit::test]
fn the_board_is_back_when_the_note_beside_it_is_closed(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &[(0., 0.), (560., 0.)], cx);
    let camera = |cx: &mut TestAppContext| shown.view(cx).read_with(cx, |view, _| view.camera);
    let before = camera(cx);
    // Where this card is, there will be its note.
    shown.double_click((570., 10.), cx);
    assert_ne!(camera(cx), before);
    assert!(shown.sight(cx).contains(shown.area(1, cx).center()));
    // Nor does it matter what is selected by then.
    shown.click((570., 20.), NONE, cx);
    shown.keys("escape", cx);
    shown.keys("escape", cx);
    assert_eq!(camera(cx), before);

    // Who has looked somewhere else in the meantime stays there.
    shown.double_click((570., 10.), cx);
    shown.scroll((570., 10.), point(0., -3.), NONE, cx);
    let looked = camera(cx);
    assert_ne!(looked, before);
    shown.act(CloseNoteBesideBoard, cx);
    assert_eq!(camera(cx), looked);
}

#[gpui_kit::test]
fn the_wheel_moves_the_board_and_zooms(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    let before = shown.sight(cx);
    shown.scroll((100., 100.), point(0., -3.), NONE, cx);
    let after = shown.sight(cx);
    assert!(after.y > before.y && after.x == before.x);
    shown.scroll((100., 100.), point(0., -3.), SHIFT, cx);
    assert!(shown.sight(cx).x > before.x, "sideways");

    // What is under the pointer stays there.
    let pointer = shown.spot((100., 100.), cx);
    let ctrl = cx.update(|cx| Modifiers::secondary_key(cx));
    for _ in 0..3 {
        shown.scroll((100., 100.), point(0., 3.), ctrl, cx);
    }
    let zoomed = shown.view(cx).read_with(cx, |view, _| view.camera.zoom);
    assert!(zoomed > 1.3, "{zoomed}");
    let now = shown.spot((100., 100.), cx);
    assert!((now - pointer).magnitude() < 0.5, "{now:?} {pointer:?}");
}

#[gpui_kit::test]
fn a_dragged_card_stays_under_the_pointer_when_the_wheel_is_turned(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    let before = shown.area(0, cx);
    let from = on_title(before);
    let to = (from.0 + 100., from.1);
    shown.press(from, NONE, cx);
    shown.pull(to, NONE, cx);
    let pointer = shown.spot(to, cx);
    shown.scroll(to, point(0., -6.), NONE, cx);
    let under = shown
        .view(cx)
        .read_with(cx, |view, cx| view.viewport(cx).to_board(pointer));
    assert!(under.1 > to.1 + 50., "the board has moved");
    shown.release(under, cx);
    let after = shown.area(0, cx);
    assert_eq!(after.x, before.x + 100.);
    let way = under.1 - from.1;
    assert!((after.y - before.y - way).abs() <= GRID / 2., "{after:?}");
}

#[gpui_kit::test]
fn dragging_the_ground_moves_the_board(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    shown.click(on_title(shown.area(0, cx)), NONE, cx);
    let before = shown.sight(cx);
    shown.drag((500., 400.), (440., 370.), NONE, cx);
    let after = shown.sight(cx);
    assert_eq!((after.x, after.y), (before.x + 60., before.y + 30.));
    let selected = shown.view(cx).read_with(cx, |view, _| view.single_card());
    assert_eq!(selected, Some(shown.app.notes[0]), "still selected");
}

#[gpui_kit::test]
fn a_board_looks_the_way_it_was_left(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    shown.scroll((100., 100.), point(0., -9.), NONE, cx);
    let ctrl = cx.update(|cx| Modifiers::secondary_key(cx));
    shown.scroll((100., 100.), point(0., -9.), ctrl, cx);
    let camera = shown.view(cx).read_with(cx, |view, _| view.camera);
    assert_ne!(camera, Camera::default());
    // It closes before that would have been stored by itself.
    close(shown.window, cx);
    let shown = shown.in_window_again(cx);
    assert_eq!(shown.view(cx).read_with(cx, |view, _| view.camera), camera);
}

#[gpui_kit::test]
fn all_of_a_board_that_nobody_has_seen_is_shown(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &[], cx);
    let store = shown.app.other_process();
    let mut board = Board::new("Far away").expect("a name");
    let places = [(5_000., 5_000.), (7_000., 6_000.)];
    let cards = shown.app.notes.iter().zip(places);
    let cards = cards.map(|(note, place)| Card {
        note: *note,
        area: card_at(place),
        ..
    });
    board.add_cards(cards).expect("room");
    store.create_board(&board).expect("stored");
    shown.app.state.update(cx, |state, cx| {
        assert!(state.open_board(Some(board.id), cx));
    });
    cx.run_until_parked();
    let sight = shown.sight(cx);
    for place in places {
        assert!(sight.encloses(card_at(place)), "{place:?} in {sight:?}");
    }
}

#[gpui_kit::test]
fn the_card_whose_note_is_edited_stays_in_sight(cx: &mut TestAppContext) {
    // At the right end of what there is room for before the note is next to the board.
    let shown = Shown::start(&["one"], &[(560., 0.)], cx);
    let area = shown.area(0, cx);
    let before = shown.sight(cx);
    assert!(before.encloses(area));
    shown.click(on_title(area), NONE, cx);
    shown.keys("enter", cx);
    let after = shown.sight(cx);
    assert!(after.width < before.width);
    assert!(after.encloses(area));
}

// ----- Pasting and dropping --------------------------------------------------

/// The note that has been put on the board last, and where it is.
fn newest(shown: &Shown, cx: &TestAppContext) -> (String, Area) {
    let card = *shown.board(cx).cards().last().expect("a card");
    (shown.app.body_on_disk(card.note), card.area)
}

#[gpui_kit::test]
fn what_is_pasted_becomes_a_card_at_the_pointer(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    // The pointer is where it was clicked last.
    shown.click((600., 300.), NONE, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("Copied\r\n\r\ntext".into()));
    shown.keys("secondary-v", cx);
    let (text, area) = newest(&shown, cx);
    assert_eq!(text, "Copied\n\ntext");
    assert!(area.contains((600., 300.)), "{area:?}");
    let selected = shown.view(cx).read_with(cx, |view, _| view.single_card());
    assert_eq!(selected, Some(shown.board(cx).cards()[1].note));

    // It can be read, and does not cover the last one.
    shown.keys("secondary-v", cx);
    let (_, next) = newest(&shown, cx);
    assert!(!next.overlaps(area), "{next:?} {area:?}");
    shown.keys("secondary-z", cx);
    assert_eq!(shown.board(cx).cards().len(), 2);
}

#[gpui_kit::test]
fn a_pasted_image_can_be_seen_as_a_whole(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    let image = Image::from_bytes(ImageFormat::Png, b"no real one".to_vec());
    cx.write_to_clipboard(ClipboardItem::new_image(&image));
    shown.call(|view, _, cx| view.paste((600., 300.), cx), cx);
    shown.rest(cx);
    let (text, _) = newest(&shown, cx);
    assert!(text.starts_with("![](images/"), "{text}");
    let whole = |cx: &mut TestAppContext| {
        let view = shown.view(cx);
        view.read_with(cx, |view, _| view.scene.whole.len())
    };
    assert_eq!(whole(cx), 1);
    shown.keys("secondary-z", cx);
    assert_eq!(shown.board(cx).cards().len(), 1, "all of it in one step");
}

#[gpui_kit::test]
fn dropped_files_become_cards(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    let folder = tempfile::tempdir().expect("temp dir");
    let files = ["# Alpha", "# Beta"].map(|text| {
        let path = folder.path().join(format!("{}.md", &text[2..]));
        std::fs::write(&path, text).expect("written");
        path
    });
    let place = shown.spot((600., 300.), cx);
    drop_files(shown.window, &files[..1], place, cx);
    let (text, area) = newest(&shown, cx);
    assert_eq!(text, "# Alpha");
    assert!(area.contains((600., 300.)), "{area:?}");

    drop_files(shown.window, &files, place, cx);
    let board = shown.board(cx);
    assert_eq!(board.cards().len(), 4);
    let areas: Vec<_> = board.cards().iter().map(|card| card.area).collect();
    for (index, area) in areas.iter().enumerate() {
        assert!(
            areas[index + 1..]
                .iter()
                .all(|other| !area.overlaps(*other))
        );
    }
    assert!(shown.sight(cx).width > 900., "no note is shown beside it");
}

#[gpui_kit::test]
fn a_shortcut_is_about_all_cards_that_are_selected(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two", "three"], &PLACES, cx);
    shown.click(on_title(shown.area(0, cx)), NONE, cx);
    shown.click(on_title(shown.area(1, cx)), SHIFT, cx);
    shown.act(TogglePinNote, cx);
    let pinned = shown
        .app
        .notes
        .iter()
        .map(|id| shown.app.on_disk(*id).pinned);
    assert_eq!(pinned.collect::<Vec<_>>(), [true, true, false]);
}

// ----- Together with the rest of the app -------------------------------------

#[gpui_kit::test]
fn what_others_do_is_seen(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    let id = shown.board(cx).id;
    let store = shown.app.other_process();
    let note = shown.app.notes[0];
    store
        .update_board::<_, floret_core::CoreError>(id, |board| {
            board.place_card(note, card_at((70., 80.)));
            Ok(())
        })
        .expect("stored");
    shown.app.reload(cx);
    assert_eq!(shown.area(0, cx), card_at((70., 80.)));

    // A note that is gone has no card, and nothing that is done here brings it back.
    shown.app.delete_elsewhere(note, cx);
    let counts = |cx: &mut TestAppContext| shown.view(cx).read_with(cx, |view, _| view.counts());
    assert_eq!(counts(cx), (1, 0));
    shown.keys("secondary-a delete", cx);
    assert_eq!(counts(cx), (0, 0));

    // With the board deleted, another one is shown.
    store
        .delete_board(id, DeleteMode::Permanent)
        .expect("deleted");
    shown.app.reload(cx);
    shown.call(|view, _, _| assert_ne!(view.board, Some(id)), cx);
}

#[gpui_kit::test]
fn notes_are_dragged_from_the_list(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES[..1], cx);
    let id = shown.app.notes[1];
    let row: &'static str = format!("row-{id}").leak();
    let row = bounds(shown.window, row, cx).expect("drawn").center();
    let to = shown.spot((500., 300.), cx);
    let mut window = VisualTestContext::from_window(shown.window, cx);
    window.simulate_mouse_move(row, None, NONE);
    window.simulate_mouse_down(row, MouseButton::Left, NONE);
    for part in [0.2, 0.6, 1.] {
        window.simulate_mouse_move(row + (to - row) * part, MouseButton::Left, NONE);
    }
    window.simulate_mouse_up(to, MouseButton::Left, NONE);
    cx.run_until_parked();
    assert_eq!(shown.area(1, cx).center(), (500., 300.));
    let selected = shown.view(cx).read_with(cx, |view, _| view.single_card());
    assert_eq!(selected, Some(id));
}

#[gpui_kit::test]
fn linked_notes_can_be_added_and_put_in_order(cx: &mut TestAppContext) {
    let shown = Shown::start(
        &["# One", "to [[One]]", "# Three", "alone"],
        &PLACES[..1],
        cx,
    );
    let notes = shown.app.notes.clone();
    shown.call(|view, _, cx| view.link(notes[0], notes[2], cx), cx);
    let missing = shown.call(|view, _, cx| view.missing_links(notes[0], cx), cx);
    assert_eq!(missing, 2);
    shown.call(|view, _, cx| view.add_linked(notes[0], cx), cx);
    let board = shown.board(cx);
    assert_eq!(board.cards().len(), 3);
    assert!(board.card(notes[3]).is_none());

    // From left to right, the way the links go, and nothing on top of another.
    shown.call(
        |view, _, cx| {
            view.select(Selection::default(), cx);
            view.tidy_up(cx);
        },
        cx,
    );
    let areas = [1, 0, 2].map(|index| shown.area(index, cx));
    assert!(areas[0].right() < areas[1].x && areas[1].right() < areas[2].x);
}

#[gpui_kit::test]
fn a_frame_and_a_window_with_tiles_can_be_made_of_each_other(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two", "three"], &PLACES, cx);
    let notes = shown.app.notes.clone();
    let area = Area::new(-20., -60., 700., 260.);
    let frame = shown.change(|board| board.add_frame("Plan", area).expect("room"), cx);
    shown.call(|view, _, cx| view.open_in_one_window(frame, cx), cx);
    shown.app.state.read_with(cx, |state, _| {
        assert_eq!(state.tile_members(notes[0]), [notes[0], notes[1]]);
        let group = state.tile_group(notes[0]).expect("they share a window");
        assert_eq!(group.layout(), GroupLayout::Stack);
        assert!(state.windows.tile_windows.contains_key(&notes[0]));
    });

    // And back: the notes go below each other, with a frame around them.
    shown.change(|board| board.remove_frames(&[frame]), cx);
    shown.call(
        |view, window, cx| view.frame_tile_window(notes[0], window, cx),
        cx,
    );
    let board = shown.board(cx);
    let [frame] = board.frames() else {
        panic!("one frame: {:?}", board.frames());
    };
    for index in [0, 1] {
        assert!(frame.area.contains(shown.area(index, cx).center()));
    }
    assert_eq!(shown.area(1, cx).x, shown.area(0, cx).x);
    assert!(shown.area(1, cx).y >= shown.area(0, cx).bottom());
    // It asks what to call it.
    assert!(has_dialog(&shown, cx));
    cx.simulate_input(shown.window, "Trip");
    shown.keys("enter", cx);
    assert_eq!(shown.board(cx).frames()[0].title, "Trip");
}

#[gpui_kit::test]
fn boards_are_made_named_and_deleted(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one"], &PLACES, cx);
    let first = shown.board(cx).id;
    shown.call(|view, window, cx| view.prompt_new_board(window, cx), cx);
    cx.simulate_input(shown.window, "Trip");
    shown.keys("enter", cx);
    assert_eq!(shown.board(cx).name(), "Trip");
    assert!(shown.board(cx).cards().is_empty());
    assert!(bounds(shown.window, "board-hint", cx).is_some());

    shown.call(|view, window, cx| view.prompt_board_name(window, cx), cx);
    shown.keys("secondary-a", cx);
    cx.simulate_input(shown.window, "Summer");
    shown.keys("enter", cx);
    assert_eq!(shown.board(cx).name(), "Summer");

    shown.call(|view, window, cx| view.confirm_delete(window, cx), cx);
    press(shown.window, "enter", cx);
    assert_eq!(shown.board(cx).id, first, "the other one is shown");
    assert_eq!(shown.app.body_on_disk(shown.app.notes[0]), "one");
}

#[gpui_kit::test]
fn the_menu_is_about_what_is_under_the_pointer(cx: &mut TestAppContext) {
    let shown = Shown::start(&["one", "two"], &PLACES, cx);
    let right_click = |place, cx: &mut TestAppContext| {
        let event = MouseDownEvent {
            position: shown.spot(place, cx),
            button: MouseButton::Right,
            click_count: 1,
            ..MouseDownEvent::default()
        };
        shown.send(event, cx);
    };
    right_click(on_title(shown.area(1, cx)), cx);
    let selected = shown.view(cx).read_with(cx, |view, _| view.single_card());
    assert_eq!(selected, Some(shown.app.notes[1]));
    // The first entry of the menu edits the note next to the board.
    shown.keys("down enter", cx);
    cx.simulate_input(shown.window, "Now ");
    close(shown.window, cx);
    assert_eq!(shown.app.body_on_disk(shown.app.notes[1]), "Now two");
}
