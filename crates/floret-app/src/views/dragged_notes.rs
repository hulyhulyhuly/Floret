//! Notes that are dragged from the list, into a category or onto the board.

use std::rc::Rc;

use floret_core::model::NoteId;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div,
};

use crate::theme::ui_rems;

#[derive(Debug, Clone)]
pub(crate) struct DraggedNotes {
    pub ids: Rc<[NoteId]>,
    /// What is written on them while they are on their way.
    pub label: SharedString,
}

impl Render for DraggedNotes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .max_w(ui_rems(220.))
            .px_2()
            .py_1()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .text_sm()
            .truncate()
            .child(self.label.clone())
    }
}
