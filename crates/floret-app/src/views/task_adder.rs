//! Adding tasks where a note is shown. A plus appears below the list of tasks that the
//! pointer is over, and turns into a line to write another one. `Enter` adds that and leaves
//! the line open for the next, so that a list can be written down without the editor.
//!
//! All of it lies on top of the text, which is that of the note and stays as it is. Where the
//! list ends is only known once the text has been drawn; if that is somewhere else than
//! before, the window is drawn once more.

use std::mem;

use floret_core::model::NoteId;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::text::{CaretAffinity, TextViewState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, Entity, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, MouseDownEvent, MouseMoveEvent,
    ParentElement as _, Pixels, Point, Rems, Render, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, canvas, div, point, px, rems, size,
};

use crate::assets::Lucide;
use crate::markdown_plugins::{PreparedMarkdown, TASK_BOX, TASK_BOX_GAP, TaskList};
use crate::state::FloretAppGlobal;
use crate::text::{AppText, tr_app};

/// The plus is a small button without a text. It is a little higher than the space below a
/// list, but not than that and what lines of text keep free above and below their letters.
const PLUS: Rems = rems(1.25);
/// The space below a list.
const GAP: Rems = rems(0.75);
/// The line to write in.
const LINE_HEIGHT: Rems = rems(2.);
/// How far it reaches beyond the box in it, with the border around that.
const LINE_PADDING: Rems = rems(0.375);
const LINE_BORDER: Pixels = px(1.);
const MAX_LINE_WIDTH: Rems = rems(30.);
/// What is left free below the line when the text is scrolled for it.
const LINE_MARGIN: Rems = rems(0.5);
/// How far the pointer moves at most during a double click.
const SAME_PLACE: Pixels = px(8.);

pub(crate) struct TaskAdder {
    /// What draws the text.
    view: Entity<TextViewState>,
    note: Option<NoteId>,
    text: Option<PreparedMarkdown>,
    /// The list that the pointer is over. A list is named by its first task, which is still
    /// the same one after another task has been added to the end of it.
    pointed: Option<usize>,
    line: Option<Line>,
    /// Where all this was drawn last.
    area: Bounds<Pixels>,
    /// The end of the list in `area`: the left edge of the text of its tasks, and the lower
    /// edge of the last line. `None` if it is not in sight.
    place: Option<Point<Pixels>>,
}

/// The line in which a new task is written.
struct Line {
    list: usize,
    input: Entity<InputState>,
    /// Where the plus was clicked.
    opened_at: Point<Pixels>,
    /// The user has not seen it yet where it is now.
    is_moved: bool,
    /// What had the focus before.
    returns_to: Option<FocusHandle>,
    _events: Subscription,
}

impl TaskAdder {
    /// For the text that `view` shows.
    pub fn new(view: Entity<TextViewState>) -> Self {
        Self {
            view,
            note: None,
            text: None,
            pointed: None,
            line: None,
            area: Bounds::default(),
            place: None,
        }
    }

    /// Takes over what is shown now. To be called whenever that is drawn.
    pub fn set_text(
        &mut self,
        note: NoteId,
        text: &PreparedMarkdown,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let is_lost = self.line.as_ref().is_some_and(|line| {
            // The list is gone, or it is that of another note.
            self.note != Some(note) || list_of(text, line.list).is_none()
        });
        if is_lost {
            self.put_away(window, cx);
        }
        let is_same = self.text.as_ref().is_some_and(|known| known.is_same(text));
        if !is_same {
            self.text = Some(text.clone());
        }
        self.note = Some(note);
    }

    /// Ends the line because there is no list any more that it could be below of. To be
    /// called instead of [`Self::set_text`] if something else is drawn.
    pub fn put_away(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(line) = self.line.take() {
            let note = self.note;
            // Not while the window is being drawn.
            window.defer(cx, move |window, cx| {
                line.add_to(note, cx);
                line.return_focus(window, cx);
            });
        }
    }

    /// Whether the user is writing a task.
    pub const fn is_open(&self) -> bool {
        self.line.is_some()
    }

    /// Whether a click is on something of this, and not on the text.
    pub fn is_hit(&self, click: &MouseDownEvent, window: &Window) -> bool {
        self.is_at(click.position, window) || self.is_second(click)
    }

    fn is_at(&self, at: Point<Pixels>, window: &Window) -> bool {
        let shown = self.place.map(|place| self.bounds_at(place, window));
        shown.is_some_and(|bounds| bounds.contains(&(at - self.area.origin)))
    }

    /// Whether this is the second half of a double click on the plus. The line that the first
    /// one has opened can be somewhere else, if the text was scrolled for it.
    fn is_second(&self, click: &MouseDownEvent) -> bool {
        let line = self.line.as_ref().filter(|_| click.click_count > 1);
        line.is_some_and(|line| {
            let way = click.position - line.opened_at;
            way.x.abs().max(way.y.abs()) < SAME_PLACE
        })
    }

    /// How much space the text needs below it that has `padding` there: more if the line has
    /// to fit in below the last list.
    pub fn room_below(&self, padding: Rems) -> Rems {
        let list = self.line.as_ref().map(|line| line.list);
        let last = self
            .text
            .as_ref()
            .and_then(PreparedMarkdown::last_task_list);
        if list.is_some() && last.map(|last| last.first) == list {
            rems(padding.0.max(LINE_HEIGHT.0 + LINE_MARGIN.0))
        } else {
            padding
        }
    }

    /// The list below which something is shown.
    fn list(&self) -> Option<usize> {
        self.line.as_ref().map(|line| line.list).or(self.pointed)
    }

    /// Where the plus or the line is in the area if the list ends at `place`.
    fn bounds_at(&self, place: Point<Pixels>, window: &Window) -> Bounds<Pixels> {
        let rem = window.rem_size();
        let box_left = place.x - (TASK_BOX_GAP + TASK_BOX).to_pixels(rem);
        if self.is_open() {
            let left = box_left - LINE_PADDING.to_pixels(rem) - LINE_BORDER;
            // As far from the right edge as from the left one.
            let width = self.area.size.width - left * 2.;
            let width = width.min(MAX_LINE_WIDTH.to_pixels(rem)).max(px(0.));
            let size = size(width, LINE_HEIGHT.to_pixels(rem));
            Bounds::new(point(left, place.y), size)
        } else {
            let center = point(
                box_left + TASK_BOX.to_pixels(rem) / 2.,
                place.y + GAP.to_pixels(rem) / 2.,
            );
            let plus = PLUS.to_pixels(rem);
            Bounds::centered_at(center, size(plus, plus))
        }
    }

    /// Where the list ends in the area, as the text was drawn last.
    fn find_place(&self, cx: &App) -> Option<Point<Pixels>> {
        let list = list_of(self.text.as_ref()?, self.list()?)?;
        let view = self.view.read(cx);
        let text = view.bounds_for_source_offset(list.last_text, CaretAffinity::Downstream)?;
        let end = view.bounds_for_source_offset(list.range.end, CaretAffinity::Upstream)?;
        Some(point(text.left(), end.bottom()) - self.area.origin)
    }

    /// Looks for the list below the pointer.
    fn point_at(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        // With a button held, it is text that is being selected.
        if self.is_open() || event.dragging() || self.is_at(event.position, window) {
            return;
        }
        let view = self.view.read(cx);
        let hit = view.source_offset_for_point(event.position);
        let lists = self.text.as_ref().map_or(&[][..], |text| text.task_lists());
        let pointed = hit.and_then(|hit| {
            let mut lists = lists.iter();
            let is_in =
                |list: &&TaskList| (list.range.start..=list.range.end).contains(&hit.offset());
            lists.find(is_in).map(|list| list.first)
        });
        self.set_pointed(pointed, cx);
    }

    /// The pointer has left the area for the plus in it, or for something else.
    fn pointer_left(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.is_at(window.mouse_position(), window) {
            self.set_pointed(None, cx);
        }
    }

    fn set_pointed(&mut self, list: Option<usize>, cx: &mut Context<Self>) {
        if self.pointed != list {
            self.pointed = list;
            self.place = self.find_place(cx);
            cx.notify();
        }
    }

    /// Looks where the list is in `area` once the text has been drawn there.
    fn keep_up(&mut self, area: Bounds<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let is_read = |text: &PreparedMarkdown| text.is_shown_by(self.view.read(cx));
        if !self.text.as_ref().is_some_and(is_read) {
            // What is on display is what the note was before.
            return;
        }
        let known = (mem::replace(&mut self.area, area), self.place);
        self.place = self.find_place(cx);
        let is_scrolled = self.scroll_to_line(window, cx);
        if is_scrolled || known != (self.area, self.place) {
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                this.update(cx, |_, cx| cx.notify()).ok();
            });
        }
    }

    /// Scrolls the text if the line is below the lower edge. Only if it has just got there:
    /// the user may want to look something up further above.
    fn scroll_to_line(&mut self, window: &Window, cx: &App) -> bool {
        let Some(place) = self.place else {
            return false;
        };
        let end = self.bounds_at(place, window).bottom() + LINE_MARGIN.to_pixels(window.rem_size());
        let is_moved = self
            .line
            .as_mut()
            .is_some_and(|line| mem::take(&mut line.is_moved));
        let missing = end - self.area.size.height;
        let scrolls = is_moved && missing > px(0.);
        if scrolls {
            self.view.read(cx).list_state().scroll_by(missing);
        }
        scrolls
    }

    /// Turns the plus into a line.
    fn open(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.pointed.take() else {
            return;
        };
        let placeholder = tr_app(cx, AppText::NewTask);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.enter(window, cx),
            InputEvent::Blur => {
                // It still has the focus if the user has only turned to another window,
                // perhaps to look for what to write.
                let line = this.line.as_ref();
                let input = line.map(|line| line.input.focus_handle(cx));
                if input.is_some_and(|input| !input.is_focused(window)) {
                    this.close(true, window, cx);
                }
            }
            _ => {}
        });
        let returns_to = window.focused(cx);
        input.update(cx, |input, cx| input.focus(window, cx));
        self.line = Some(Line {
            list,
            input,
            opened_at: click.position(),
            is_moved: true,
            returns_to,
            _events: events,
        });
        self.place = self.find_place(cx);
        cx.notify();
    }

    /// Adds what is written and makes room for the next task. Like in the editor, a line
    /// without a text is the end of the list.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = &mut self.line else {
            return;
        };
        if line.input.read(cx).value().trim().is_empty() {
            self.close(false, window, cx);
            return;
        }
        line.add_to(self.note, cx);
        line.is_moved = true;
        line.input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn close(&mut self, adds: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.line.take() else {
            return;
        };
        if adds {
            line.add_to(self.note, cx);
        }
        line.return_focus(window, cx);
        self.place = None;
        cx.notify();
    }

    fn render_plus(&self, cx: &mut Context<Self>) -> AnyElement {
        Button::new("add-task")
            .xsmall()
            .ghost()
            .icon(Lucide::Plus)
            .text_color(cx.theme().muted_foreground)
            .tooltip(tr_app(cx, AppText::AddTask))
            .on_click(cx.listener(|this, click, window, cx| this.open(click, window, cx)))
            .into_any_element()
    }

    fn render_line(line: &Line, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        h_flex()
            .size_full()
            .items_center()
            .pl(LINE_PADDING)
            .bg(theme.popover)
            .border(LINE_BORDER)
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_sm()
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.close(false, window, cx);
                cx.stop_propagation();
            }))
            .child(
                // The box that the task will have, right below that of the others.
                div()
                    .flex_none()
                    .size(TASK_BOX)
                    .rounded(theme.radius / 2.)
                    .border_1()
                    .border_color(theme.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&line.input).small().appearance(false)),
            )
            .into_any_element()
    }
}

impl Line {
    /// Adds what is written here to its list in `note`.
    fn add_to(&self, note: Option<NoteId>, cx: &mut App) {
        let text = self.input.read(cx).value().to_string();
        if let Some(note) = note.filter(|_| !text.trim().is_empty()) {
            let list = self.list;
            FloretAppGlobal::state(cx).update(cx, |state, cx| {
                state.add_task(note, Some(list), text, cx);
            });
        }
    }

    /// Gives the focus back, unless the user has gone somewhere else already.
    fn return_focus(&self, window: &mut Window, cx: &mut App) {
        if self.input.focus_handle(cx).is_focused(window) {
            match &self.returns_to {
                Some(handle) => window.focus(handle, cx),
                None => window.blur(cx),
            }
        }
    }
}

/// The list with the task `first`.
fn list_of(text: &PreparedMarkdown, first: usize) -> Option<&TaskList> {
    text.task_lists().iter().find(|list| list.first == first)
}

impl Render for TaskAdder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        // It comes after the text, which has been drawn by then.
        let look = canvas(
            |_, _, _| {},
            move |area, (), window, cx| {
                this.update(cx, |this, cx| this.keep_up(area, window, cx))
                    .ok();
            },
        );
        let bounds = self.place.map(|place| self.bounds_at(place, window));
        let shown = bounds.map(|bounds| {
            let content = match &self.line {
                Some(line) => Self::render_line(line, cx),
                None => self.render_plus(cx),
            };
            let name = if self.is_open() {
                "new-task"
            } else {
                "add-task"
            };
            div()
                .id(name)
                .debug_selector(move || name.into())
                .absolute()
                .left(bounds.left())
                .top(bounds.top())
                .w(bounds.size.width)
                .h(bounds.size.height)
                // A click there is not one on the text behind it.
                .block_mouse_except_scroll()
                .on_hover(cx.listener(|this, is_hovered: &bool, window, cx| {
                    if !is_hovered {
                        this.pointer_left(window, cx);
                    }
                }))
                .child(content)
        });
        div()
            .id("task-adder")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .on_mouse_move(cx.listener(|this, event, window, cx| {
                this.point_at(event, window, cx);
            }))
            .capture_any_mouse_down(cx.listener(|this, click, _, cx| {
                if this.is_second(click) {
                    // The text would take the focus from the line, which would close it.
                    cx.stop_propagation();
                }
            }))
            .on_hover(cx.listener(|this, is_hovered: &bool, window, cx| {
                if !is_hovered {
                    this.pointer_left(window, cx);
                }
            }))
            .child(look.absolute().size_full())
            .children(shown)
    }
}
