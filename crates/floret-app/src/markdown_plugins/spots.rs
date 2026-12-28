//! What there is to click on in a text: found by the point, for where `TextView` cannot hear
//! of the pointer itself, and for clicks that only just miss a checkbox.

use gpui_kit::component::text::{CaretAffinity, SourceHit, TextViewState};
use gpui_kit::{Bounds, Pixels, Point, Rems, SharedString, px, rems};

use super::prepare::Rendered;
use super::sections::Heading;

/// The box that `TextView` draws in front of the text of a task, and the gap between the two.
pub const TASK_BOX: Rems = rems(0.9375);
pub const TASK_BOX_GAP: Rems = rems(0.5);
/// How far left of its text a click still belongs to a task. This leaves as much on the other
/// side of the box.
const TASK_ROOM: Rems = rems(TASK_BOX.0 + 2. * TASK_BOX_GAP.0);
/// And how far above and below the line: half of the gap between two tasks.
const TASK_GAP: Pixels = px(2.);

/// Something in a text that a click does something with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spot {
    /// The checkbox of the task with this index.
    Task(usize),
    /// A link to this address.
    Link(SharedString),
    /// The heading of the section with this index, which can be opened or closed.
    Section(usize),
}

impl Rendered {
    /// What is at `point`. `view` shows this text, with this size of a rem.
    pub fn spot_at(&self, view: &TextViewState, point: Point<Pixels>, rem: Pixels) -> Option<Spot> {
        if let Some(task) = self.task_beside(view, point, rem) {
            return Some(Spot::Task(task));
        }
        let hit = view.source_offset_for_point(point)?;
        let place = match hit.atom() {
            // An image can be a link as a whole, and a heading always is.
            Some(atom) => atom.start,
            None if is_on_text(view, &hit, point) => match hit.affinity() {
                CaretAffinity::Downstream => hit.offset(),
                // The letter that the point is on is in front of that.
                CaretAffinity::Upstream => hit.offset().checked_sub(1)?,
            },
            None => return None,
        };
        let url = self.link_at(place)?;
        match Heading::from_url(&url) {
            Some(heading) => heading.section.map(Spot::Section),
            None => Some(Spot::Link(url)),
        }
    }

    /// The task whose checkbox is at `point`, or right beside it.
    pub fn task_beside(
        &self,
        view: &TextViewState,
        point: Point<Pixels>,
        rem: Pixels,
    ) -> Option<usize> {
        let nearest = view.source_offset_for_point(point)?;
        let (index, text_start) = self.task_before(nearest.offset())?;
        let text = view.bounds_for_source_offset(text_start, CaretAffinity::Downstream)?;
        let is_beside = (text.left() - TASK_ROOM.to_pixels(rem)..text.left()).contains(&point.x)
            && (text.top() - TASK_GAP..text.bottom() + TASK_GAP).contains(&point.y);
        is_beside.then_some(index)
    }
}

/// Whether `point` is on the text that is nearest to it, and not somewhere in the space
/// around that.
fn is_on_text(view: &TextViewState, hit: &SourceHit, point: Point<Pixels>) -> bool {
    let caret = view.bounds_for_source_offset(hit.offset(), hit.affinity());
    caret.is_some_and(|Bounds { origin, size }| {
        // No letter is wider than a line is high, and the caret is at the nearer side of it.
        (point.x - origin.x).abs() <= size.height / 2.
            && (origin.y..=origin.y + size.height).contains(&point.y)
    })
}
