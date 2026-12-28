//! A window that the tiles of several notes share: below each other, or behind tabs.
//!
//! One of the notes is in front: that of the selected tab or, in a stack, the one that
//! the user turned to last. The shortcuts, the inline editor and the links at the bottom
//! are those of that note. The window itself, with its place, its layer and whether it is
//! rolled up, belongs to the group ([`TileGroup`]).
//!
//! Notes come into a window by the list that [`JoinTile`] opens, by dragging their tile
//! there ([`super::docking`]), or all at once if they are linked ([`StackLinkedTiles`]).

use std::sync::Arc;

use floret_core::groups::{GroupLayout, Side, TileGroup};
use floret_core::i18n::TextKey;
use floret_core::markdown::TaskProgress;
use floret_core::model::{Note, NoteId};
use gpui_kit::component::button::Button;
use gpui_kit::component::text::TextViewState;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, ParentElement as _, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};

use super::TileView;
use super::header::tool;
use crate::actions::{
    CloseAllTiles, DetachTile, JoinTile, ShortcutId, ShowNextTile, ShowPreviousTile,
    StackLinkedTiles, ToggleTileLayout,
};
use crate::assets::Lucide;
use crate::state::{AppState, FloretAppGlobal, TileFrame};
use crate::text::{AppText, tr, tr_app};
use crate::theme::{NotePalette, note_palette_for, ui_rems};
use crate::views::color_orb::{PaletteSide, color_orb};
use crate::views::color_palette::ColorTarget;
use crate::views::command_palette::PaletteContent;
use crate::views::note_text::{NoteText, text_below_title};
use crate::views::step_around;
use crate::views::task_adder::TaskAdder;
use crate::views::tile_links::{link_arrow, shows_links};
use crate::views::tile_placement::place_beside;
use crate::views::widgets::color_dot;

/// Sizes at 100 % UI scale.
const TAB_ROW_HEIGHT: f32 = 28.;
const TAB_MAX_WIDTH: f32 = 150.;
const CARD_HEADER_HEIGHT: f32 = 28.;
/// Rather than to show less of a note than this, with its header, a stack scrolls.
const CARD_MIN_HEIGHT: f32 = 104.;
/// Most tiles that are stacked because they are linked.
const MAX_STACKED: usize = 6;

/// What a window keeps of a note in it.
pub(super) struct Card {
    /// All of the text. What is shown of it can do without the title.
    pub(super) body: Arc<str>,
    pub(super) text: NoteText,
    pub(super) progress: TaskProgress,
    /// How far the text is scrolled, among other things. Still the same when the user
    /// comes back from another tab.
    pub(super) view: Entity<TextViewState>,
    /// The same for the Markdown as it is written.
    pub(super) source_scroll: ScrollHandle,
    pub(super) adder: Entity<TaskAdder>,
    _changes: [Subscription; 2],
}

impl Card {
    fn new(cx: &mut Context<TileView>) -> Self {
        let view = cx.new(|cx| TextViewState::markdown("", cx));
        let adder = cx.new(|_| TaskAdder::new(view.clone()));
        Self {
            body: Arc::default(),
            text: NoteText::new(FloretAppGlobal::state(cx).read(cx)),
            progress: TaskProgress::default(),
            source_scroll: ScrollHandle::new(),
            _changes: [
                cx.observe(&view, |_, _, cx| cx.notify()),
                cx.observe(&adder, |_, _, cx| cx.notify()),
            ],
            view,
            adder,
        }
    }
}

/// Whether the title of a window names all notes in it, and not just the one in front: if
/// nothing below it does.
pub(super) fn names_all(layout: Option<GroupLayout>, shaded: bool) -> bool {
    match layout {
        None => false,
        Some(GroupLayout::Stack) => true,
        Some(GroupLayout::Tabs) => shaded,
    }
}

/// What the window of `front` is called.
pub(super) fn window_title(front: &Note, frame: &TileFrame, state: &AppState) -> String {
    let untitled = state.locale().tr(TextKey::Untitled);
    let layout = state.tile_group(front.id).map(TileGroup::layout);
    if !names_all(layout, frame.shaded) {
        return front.display_title(untitled);
    }
    let notes = state.tile_members(front.id).iter();
    let titles: Vec<_> = notes
        .filter_map(|id| Some(state.note(*id)?.display_title(untitled)))
        .collect();
    titles.join(" · ")
}

/// The notes linked with `source` that are not in the same window.
pub(crate) fn linked_elsewhere(source: NoteId, state: &AppState) -> impl Iterator<Item = NoteId> {
    let linked = state.linked_with(source).iter().map(|linked| linked.id);
    linked.filter(move |id| !state.tile_members(source).contains(id))
}

/// Those of them that have a tile on the desktop. No more than fit into one stack with it.
pub(crate) fn stackable_tiles(source: NoteId, state: &AppState) -> Vec<NoteId> {
    linked_elsewhere(source, state)
        .filter(|id| state.windows.tile_windows.contains_key(id))
        .take(MAX_STACKED - 1)
        .collect()
}

/// The button that changes the layout of a window from `layout`: its icon and what it does.
pub(super) fn layout_change(layout: GroupLayout) -> (Lucide, AppText) {
    match layout {
        GroupLayout::Stack => (Lucide::PanelTop, AppText::ShowAsTabs),
        GroupLayout::Tabs => (Lucide::Rows2, AppText::ShowAsStack),
    }
}

impl TileView {
    /// The notes in this window, in their order.
    pub(super) fn members(&self, cx: &App) -> Vec<NoteId> {
        self.app.read(cx).tile_members(self.note_id).to_vec()
    }

    /// Brings what the window keeps of its notes up to date, but for what it shows of their
    /// texts ([`Self::refresh_text`]).
    pub(super) fn refresh_cards(&mut self, cx: &mut Context<Self>) {
        let notes = &self.contents.notes;
        self.cards.retain(|id, _| notes.contains(id));
        for id in notes {
            let card = self.cards.entry(*id).or_insert_with(|| Card::new(cx));
            if let Some(note) = self.app.read(cx).note(*id)
                && *card.body != *note.body
            {
                card.body = Arc::from(note.body.as_str());
                card.progress = floret_core::markdown::task_progress(&note.body);
            }
        }
    }

    /// Brings the text that is shown of `note` up to date. It leaves out the title if that
    /// is above it anyway, unless there is nothing else.
    pub(super) fn refresh_text(&mut self, note: &Note, has_title: bool, cx: &App) {
        let below = has_title.then(|| text_below_title(note));
        let shown = below
            .filter(|text| !text.trim().is_empty())
            .unwrap_or(&note.body);
        if let Some(card) = self.cards.get_mut(&note.id) {
            card.text.set(Some(note.id), shown, self.app.read(cx));
        }
    }

    // ----- The note in front ------------------------------------------------

    /// Turns to a note in this window because the user did.
    pub(super) fn bring_to_front(
        &mut self,
        id: NoteId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.note_id != id {
            self.app
                .update(cx, |state, cx| state.bring_tile_to_front(id, cx));
            self.show(id, window, cx);
        }
    }

    /// Turns to the note `step` places after this one. The first one follows the last.
    fn show_neighbor(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let members = self.members(cx);
        let Some(index) = members.iter().position(|id| *id == self.note_id) else {
            return;
        };
        let next = step_around(index, step, members.len());
        self.bring_to_front(members[next], window, cx);
        self.scroll_to_front(cx);
    }

    /// Makes sure that the tab or the card of the note in front is in sight.
    pub(super) fn scroll_to_front(&self, cx: &App) {
        let members = self.members(cx);
        if let Some(index) = members.iter().position(|id| *id == self.note_id) {
            self.tabs_scroll.scroll_to_item(index);
            self.stack_scroll.scroll_to_item(index);
        }
    }

    pub(super) fn on_show_next(
        &mut self,
        _: &ShowNextTile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_neighbor(1, window, cx);
    }

    pub(super) fn on_show_previous(
        &mut self,
        _: &ShowPreviousTile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_neighbor(-1, window, cx);
    }

    // ----- Joining and leaving ------------------------------------------------

    pub(super) fn on_join(&mut self, _: &JoinTile, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_guest(self.note_id, window, cx);
    }

    /// Lets the user choose a note that comes into this window, next to `id`.
    pub(super) fn choose_guest(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(PaletteContent::JoinTile(id), window, cx);
    }

    pub(super) fn choose_link(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(PaletteContent::LinksOf(id), window, cx);
    }

    /// Shows `guest` in this window, too, next to `host`.
    pub(super) fn join(
        &mut self,
        host: NoteId,
        guest: NoteId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_all_bounds(window, cx);
        // A window with one note gets tabs: they leave it as large as it is.
        let is_alone = self.contents.layout.is_none();
        let layout = is_alone.then_some(GroupLayout::Tabs);
        self.app.update(cx, |state, cx| {
            state.join_tiles(host, &[guest], layout, Side::After, guest, cx);
        });
    }

    pub(super) fn on_stack_linked(
        &mut self,
        _: &StackLinkedTiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stack_linked(self.note_id, window, cx);
    }

    /// Puts the [`stackable_tiles`] of `id` below it, into this window.
    pub(super) fn stack_linked(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        let linked = stackable_tiles(id, self.app.read(cx));
        if linked.is_empty() {
            self.hint(AppText::NoLinkedTiles, cx);
            return;
        }
        self.save_all_bounds(window, cx);
        let layout = Some(GroupLayout::Stack);
        self.app.update(cx, |state, cx| {
            state.join_tiles(id, &linked, layout, Side::After, id, cx);
        });
    }

    pub(super) fn on_detach(
        &mut self,
        _: &DetachTile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.detach(self.note_id, window, cx);
    }

    /// Gives `id` a window of its own again, next to this one.
    pub(super) fn detach(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        if self.contents.layout.is_none() {
            return;
        }
        self.save_before_close(window, cx);
        let place = place_beside(id, window, cx);
        self.app
            .update(cx, |state, cx| state.detach_tile(id, place, cx));
    }

    /// Closes the tile of `id`. The window goes with the last one.
    pub(super) fn close_note(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        if self.contents.layout.is_none() {
            self.close(window, cx);
            return;
        }
        self.save_before_close(window, cx);
        self.app
            .update(cx, |state, cx| state.close_tiles(&[id], cx));
    }

    pub(super) fn on_close_all(
        &mut self,
        _: &CloseAllTiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(window, cx);
    }

    // ----- How they share the window --------------------------------------------

    pub(super) fn on_toggle_layout(
        &mut self,
        _: &ToggleTileLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_layout(window, cx);
    }

    pub(super) fn toggle_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(layout) = self.contents.layout.map(GroupLayout::toggled) else {
            return;
        };
        // The height that it gets is a multiple of the stored one, or a part of it.
        self.save_bounds(window, cx);
        let id = self.note_id;
        self.app.update(cx, |state, cx| {
            state.rearrange_tile_group(id, |group| group.set_layout(layout), cx);
        });
    }

    /// Whether only the header of `id` is there, in a stack.
    pub(super) fn is_collapsed(&self, id: NoteId, cx: &App) -> bool {
        let group = self.app.read(cx).tile_group(id);
        group.is_some_and(|group| group.layout() == GroupLayout::Stack && group.is_collapsed(id))
    }

    pub(super) fn set_collapsed(
        &mut self,
        id: NoteId,
        collapsed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if collapsed {
            if self.is_edited(id) {
                self.stop_editing(window, cx);
            }
            // The text that goes out of sight may have it.
            window.focus(&self.focus_handle, cx);
        }
        self.app.update(cx, |state, cx| {
            state.update_tile_group(id, |group| group.set_collapsed(id, collapsed), cx);
        });
    }

    fn toggle_collapsed(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        let collapsed = self.is_collapsed(id, cx);
        self.set_collapsed(id, !collapsed, window, cx);
    }

    // ----- Rendering --------------------------------------------------------------

    pub(super) fn join_tool(&self, cx: &mut Context<Self>) -> Button {
        let hint = ShortcutId::TileJoin.hint(tr_app(cx, AppText::JoinTile), cx);
        tool("tile-join", Lucide::Plus, hint).on_click(cx.listener(|this, _, window, cx| {
            this.choose_guest(this.note_id, window, cx);
        }))
    }

    /// The button that shows the notes in the window in the other way.
    pub(super) fn layout_tool(&self, cx: &mut Context<Self>) -> Button {
        let (icon, text) = layout_change(self.contents.layout.unwrap_or_default());
        let hint = ShortcutId::TileLayout.hint(tr_app(cx, text), cx);
        tool("tile-layout", icon, hint)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_layout(window, cx)))
    }

    pub(super) fn detach_tool(&self, id: NoteId, cx: &mut Context<Self>) -> Button {
        let hint = ShortcutId::TileDetach.hint(tr_app(cx, AppText::DetachTile), cx);
        tool("tile-detach", Lucide::SquareArrowOutUpRight, hint)
            .on_click(cx.listener(move |this, _, window, cx| this.detach(id, window, cx)))
    }

    /// Closes one of several notes.
    pub(super) fn close_tool(&self, id: NoteId, cx: &mut Context<Self>) -> Button {
        let hint = ShortcutId::TileClose.hint(tr(cx, TextKey::CloseTile), cx);
        tool("tile-close-one", Lucide::Close, hint)
            .on_click(cx.listener(move |this, _, window, cx| this.close_note(id, window, cx)))
    }

    /// What the tab and the card of a note have in common: they show its links, a click
    /// turns to it, the middle button closes it, and it can be dragged.
    fn stands_for(
        &self,
        element: Stateful<Div>,
        id: NoteId,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let has_links = self.app.read(cx).config().tile_links;
        element
            .when(has_links, |this| shows_links(this, id, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.bring_to_front(id, window, cx);
                    this.on_tile_pressed(id, event, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    this.close_note(id, window, cx);
                }),
            )
            .when(self.is_dragged(id), |this| this.opacity(0.5))
    }

    /// The row with a tab for each note.
    pub(super) fn render_tabs(
        &self,
        notes: &[Note],
        palette: &NotePalette,
        opacity: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tabs: Vec<_> = notes
            .iter()
            .enumerate()
            .map(|(index, note)| self.render_tab(index, note, opacity, cx))
            .collect();
        h_flex()
            .flex_none()
            .w_full()
            .h(ui_rems(TAB_ROW_HEIGHT))
            .pr_1p5()
            .gap_1()
            .bg(palette.header_bg.opacity(opacity))
            .border_b_1()
            .border_color(palette.border)
            .text_xs()
            .child(
                h_flex()
                    .id("tile-tabs")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .track_scroll(&self.tabs_scroll)
                    .children(tabs),
            )
            .child(
                h_flex()
                    .debug_selector(|| "tab-tools".into())
                    .flex_none()
                    .gap_0p5()
                    .child(self.detach_tool(self.note_id, cx))
                    .child(self.join_tool(cx))
                    .child(self.layout_tool(cx)),
            )
    }

    fn render_tab(
        &self,
        index: usize,
        note: &Note,
        opacity: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = note.id;
        let is_front = id == self.note_id;
        let palette = note_palette_for(note.color, cx);
        let paper = palette.surface_bg.opacity(opacity);
        let title: SharedString = note.display_title(tr(cx, TextKey::Untitled)).into();
        let tab = h_flex()
            .id(("tile-tab", index))
            .debug_selector(move || format!("tile-tab-{index}"))
            .flex_none()
            .h_full()
            .max_w(ui_rems(TAB_MAX_WIDTH))
            .px_2()
            .gap_1()
            .border_r_1()
            .border_color(palette.border)
            .text_color(palette.accent)
            .map(|this| {
                if is_front {
                    // Of one piece with the text below.
                    this.pr_1().font_semibold().bg(paper)
                } else {
                    this.cursor_pointer()
                        .hover(|this| this.bg(paper.opacity(0.5)))
                }
            })
            .child(color_dot(note.color, ui_rems(8.), cx))
            .when_some(link_arrow(note, cx), |this, arrow| {
                this.child(Icon::new(arrow).xsmall().flex_none())
            })
            .child(div().min_w_0().truncate().child(title))
            .when(is_front, |this| {
                this.child(not_dragged(div().child(self.close_tool(id, cx))))
            });
        let tab = self.stands_for(tab, id, cx);
        self.with_menu(tab, id, false, cx)
    }

    /// All notes below each other. The window scrolls if it is too low for them.
    pub(super) fn render_stack(
        &self,
        notes: &[Note],
        opacity: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_filled = notes.iter().any(|note| !self.is_collapsed(note.id, cx));
        let mut cards = Vec::new();
        for (index, note) in notes.iter().enumerate() {
            cards.push(self.render_card(index, note, opacity, window, cx));
        }
        let last = notes.last().filter(|_| !is_filled);
        let rest = last.map(|note| {
            let paper = note_palette_for(note.color, cx).surface_bg;
            div().flex_1().bg(paper.opacity(opacity))
        });
        v_flex()
            .id("tile-stack")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.stack_scroll)
            .children(cards)
            .children(rest)
    }

    fn render_card(
        &self,
        index: usize,
        note: &Note,
        opacity: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = note.id;
        let palette = note_palette_for(note.color, cx);
        let is_collapsed = self.is_collapsed(id, cx);
        let header = self.render_card_header(index, note, &palette, opacity, window, cx);
        let body = (!is_collapsed).then(|| {
            self.text_area("card-body", id, cx, |this, cx| {
                this.debug_selector(move || format!("tile-card-body-{index}"))
                    .child(self.render_body(note, window, cx))
            })
        });
        v_flex()
            // Not by its place in the stack, which can change.
            .id(SharedString::from(format!("card-{id}")))
            .debug_selector(move || format!("tile-card-{index}"))
            .map(|this| {
                if is_collapsed {
                    this.flex_none()
                } else {
                    // Of the height, as much as its tile has when it stands alone.
                    this.flex_grow(note.geometry.height.max(1.))
                        .flex_shrink(1.)
                        .flex_basis(px(0.))
                        .min_h(ui_rems(CARD_MIN_HEIGHT))
                }
            })
            .bg(palette.surface_bg.opacity(opacity))
            .text_color(palette.foreground)
            .child(header)
            .children(body)
            .into_any_element()
    }

    fn render_card_header(
        &self,
        index: usize,
        note: &Note,
        palette: &NotePalette,
        opacity: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = note.id;
        let is_front = id == self.note_id;
        let plan = self.plan_card_header(note, window, cx);
        let progress = self.progress_badge(note, &plan, cx);
        let (icon, text) = if self.is_collapsed(id, cx) {
            (Lucide::ChevronRight, AppText::ExpandCard)
        } else {
            (Lucide::ChevronDown, AppText::CollapseCard)
        };
        let collapse = tool("card-collapse", icon, tr_app(cx, text).into()).on_click(
            cx.listener(move |this, _, window, cx| this.toggle_collapsed(id, window, cx)),
        );
        let title = h_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .when(is_front, |this| this.font_semibold())
            .when_some(link_arrow(note, cx), |this, arrow| {
                this.child(Icon::new(arrow).small().flex_none())
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(note.display_title(tr(cx, TextKey::Untitled))),
            );
        let target = ColorTarget::Note(id);
        let keys = ShortcutId::TileColor;
        let color = color_orb(target, note.color, keys, PaletteSide::Below, window, cx);
        let frame = self.app.read(cx).tile_frame(id).filter(|_| is_front);
        let tools =
            frame.map(|frame| not_dragged(self.card_tools(note, &frame, &plan, window, cx)));
        let header = h_flex()
            .id("card-header")
            .debug_selector(move || format!("tile-card-header-{index}"))
            .flex_none()
            .w_full()
            .h(ui_rems(CARD_HEADER_HEIGHT))
            .px_1()
            .gap_1()
            .bg(palette.header_bg.opacity(opacity))
            .border_color(palette.border)
            // The first one is right below that of the title bar.
            .when(index > 0, |this| this.border_t_1())
            .border_b_1()
            .text_sm()
            .text_color(palette.accent)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if event.click_count == 2 {
                        this.toggle_collapsed(id, window, cx);
                    }
                }),
            )
            .child(
                div()
                    .debug_selector(move || format!("tile-card-collapse-{index}"))
                    .flex_none()
                    .child(collapse),
            )
            .child(color)
            .child(title)
            .children(progress)
            .children(tools);
        let header = self.stands_for(header, id, cx);
        self.with_menu(header, id, false, cx)
    }
}

/// Lets `tools` keep the mouse button to themselves, so that the tab or the header that they
/// are in is not dragged by them.
fn not_dragged(tools: Div) -> Div {
    tools
        .flex_none()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use floret_core::model::NoteGeometry;
    use floret_core::storage::NoteStore as _;
    use gpui_kit::{
        Modifiers, Pixels, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, size,
    };

    use super::*;
    use crate::actions::{CloseWindow, EditInPlace, ToggleTileShade};
    use crate::state::AppEvent;
    use crate::test_app::{
        TestApp, act_and_type, bounds, close, grant_resize, press, resize, view,
    };
    use crate::tile_history::TileUnit;
    use crate::views::tile::testing::{
        act, click_on, frame, front, join, messages, start, title, windows,
    };
    use crate::views::tile::{hide_tile_windows, restore_tile_window, tile_unshaded_min_size};

    #[gpui_kit::test]
    fn a_note_from_the_list_comes_into_the_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["host", "alpha", "alpine"], cx);
        let window = app.open_tile(app.notes[0], cx);
        act_and_type(window, JoinTile, "alpha", cx);
        cx.simulate_keystrokes(window, "enter");
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [[0, 1]]);
        assert_eq!(front(&app, window, cx), 1, "the new one is in front");
        assert!(bounds(window, "tile-tab-1", cx).is_some());

        // The list has no note that is there already.
        act_and_type(window, JoinTile, "alp", cx);
        cx.simulate_keystrokes(window, "enter");
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [[0, 1, 2]]);
        assert_eq!(frame(&app, 0, cx).unit, frame(&app, 2, cx).unit);
    }

    #[gpui_kit::test]
    fn tiles_leave_their_window_one_by_one(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        act(window, ShowNextTile, cx);
        assert_eq!(front(&app, window, cx), 1);
        act(window, DetachTile, cx);
        assert_eq!(windows(&app, cx), [vec![0, 2], vec![1]]);
        assert_eq!(front(&app, window, cx), 2, "the one after it");
        let own = app.open_tile(app.notes[1], cx);
        assert_ne!(own, window);

        // The window is left to the last one.
        act(window, CloseWindow, cx);
        assert_eq!(windows(&app, cx), [[0], [1]]);
        assert_eq!(front(&app, window, cx), 0);
        assert_eq!(frame(&app, 0, cx).unit, TileUnit::Note(app.notes[0]));
        assert_eq!(bounds(window, "tile-tab-0", cx), None);
        act(window, CloseWindow, cx);
        assert_eq!(windows(&app, cx), [[1]]);
        let is_open = |index: usize| {
            let note = app.other_process().load(app.notes[index]);
            note.expect("load").tile_open
        };
        assert_eq!([0, 1, 2].map(is_open), [false, true, false]);
    }

    #[gpui_kit::test]
    fn the_close_button_of_the_window_closes_all_tiles(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second"], GroupLayout::Stack, cx);
        act(window, CloseAllTiles, cx);
        assert!(windows(&app, cx).is_empty());
        assert!(app.other_process().tile_groups().expect("read").is_empty());
        for id in &app.notes {
            let note = app.other_process().load(*id).expect("load");
            assert!(!note.tile_open);
        }
    }

    #[gpui_kit::test]
    fn a_window_that_was_closed_comes_back_with_all_tiles(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        let before = frame(&app, 0, cx);
        act(window, CloseAllTiles, cx);
        assert!(windows(&app, cx).is_empty());

        let window = app.open_tile(app.notes[1], cx);
        assert_eq!(windows(&app, cx), [[0, 1, 2]]);
        assert_eq!(front(&app, window, cx), 1);
        assert_eq!(frame(&app, 0, cx), before);
    }

    #[gpui_kit::test]
    fn what_is_typed_is_saved_when_another_tile_comes_to_the_front(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        let is_editing = |cx: &mut TestAppContext| {
            view::<TileView>(window, cx).read_with(cx, |tile, _| tile.is_editing())
        };
        act_and_type(window, EditInPlace, "one ", cx);
        assert!(is_editing(cx));
        click_on(window, "tile-tab-1", cx);
        assert!(!is_editing(cx));
        assert_eq!(front(&app, window, cx), 1);
        assert!(app.body_on_disk(app.notes[0]).contains("one "));

        // Also when the note is taken out, or the window goes.
        act_and_type(window, EditInPlace, "two ", cx);
        act(window, DetachTile, cx);
        assert!(app.body_on_disk(app.notes[1]).contains("two "));
        act_and_type(window, EditInPlace, "three ", cx);
        let edited = front(&app, window, cx);
        act(window, CloseAllTiles, cx);
        assert!(app.body_on_disk(app.notes[edited]).contains("three "));
    }

    #[gpui_kit::test]
    fn others_can_change_what_is_in_a_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["first", "second", "third"], cx);
        let [first, second, third] = app.notes[..] else {
            panic!("three notes");
        };
        let tiles = [first, second].map(|id| app.open_tile(id, cx));
        app.other_process()
            .join_tiles(
                second,
                &[first, third],
                Some(GroupLayout::Tabs),
                Side::After,
            )
            .expect("join");
        app.reload(cx);
        assert_eq!(windows(&app, cx), [[1, 0, 2]]);
        assert_eq!(app.open_tile(second, cx), tiles[1], "that window stays");
        assert!(
            tiles[0].update(cx, |_, _, _| ()).is_err(),
            "and this one goes"
        );

        // The one in front is deleted. The next one takes its place.
        click_on(tiles[1], "tile-tab-1", cx);
        assert_eq!(front(&app, tiles[1], cx), 0);
        app.delete_elsewhere(first, cx);
        assert_eq!(front(&app, tiles[1], cx), 2);
        // The last but one is closed.
        app.other_process().close_tiles(&[third]).expect("close");
        app.reload(cx);
        assert_eq!(windows(&app, cx), [[1]]);
        assert_eq!(front(&app, tiles[1], cx), 1);
        assert_eq!(bounds(tiles[1], "tile-tab-0", cx), None);
    }

    #[gpui_kit::test]
    fn notes_grouped_while_their_tiles_open_get_one_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["first", "second"], cx);
        // As a script does: two tiles, and right after that one window for both.
        for id in &app.notes {
            app.state.update(cx, |state, cx| {
                state.request(AppEvent::RequestOpenTile(*id), cx);
            });
        }
        app.other_process()
            .join_tiles(app.notes[0], &app.notes[1..], None, Side::After)
            .expect("join");
        app.state.update(cx, |state, cx| state.reload_from_disk(cx));
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [[0, 1]]);
        assert_eq!(cx.windows().len(), 1);
    }

    /// Which of the notes of the only window is in front according to the disk.
    fn front_on_disk(app: &TestApp) -> Option<usize> {
        let stored = app.other_process().tile_groups().expect("read");
        let front = stored.of(app.notes[0]).map(TileGroup::front)?;
        app.notes.iter().position(|note| *note == front)
    }

    #[gpui_kit::test]
    fn the_tile_in_front_is_stored_soon(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        click_on(window, "tile-tab-1", cx);
        click_on(window, "tile-tab-2", cx);
        assert_eq!(front_on_disk(&app), Some(0), "not at every click");
        app.wait(Duration::from_secs(1), cx);
        assert_eq!(front_on_disk(&app), Some(2));

        // One that joins comes to the front, too.
        act(window, DetachTile, cx);
        let guest = app.notes[2];
        app.state.update(cx, |state, cx| {
            assert!(state.join_tiles(app.notes[0], &[guest], None, Side::After, guest, cx));
        });
        app.wait(Duration::from_secs(1), cx);
        assert_eq!(front_on_disk(&app), Some(2));
    }

    #[gpui_kit::test]
    fn hidden_windows_come_back_as_they_were(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        click_on(window, "tile-tab-1", cx);
        cx.update(hide_tile_windows);
        cx.run_until_parked();
        assert!(windows(&app, cx).is_empty() && cx.windows().is_empty());
        assert_eq!(front_on_disk(&app), Some(1));

        assert_eq!(cx.update(crate::commands::restore_tiles), 1);
        // Asking for another one of them does not make a second window.
        cx.update(|cx| restore_tile_window(app.notes[2], cx));
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [[0, 1, 2]]);
        let [window] = cx.windows()[..] else {
            panic!("one window");
        };
        assert_eq!(front(&app, window, cx), 1);
    }

    #[gpui_kit::test]
    fn a_stack_shows_all_notes_and_tabs_show_one(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Stack, cx);
        let drawn = |selectors: [&'static str; 3], cx: &mut TestAppContext| {
            selectors.map(|selector| bounds(window, selector, cx).is_some())
        };
        let bodies = ["tile-card-body-0", "tile-card-body-1", "tile-card-body-2"];
        assert_eq!(drawn(bodies, cx), [true; 3]);
        assert_eq!(title(window, cx), "first · second · third");

        // A click into another one brings it to the front and does nothing else.
        click_on(window, "tile-card-body-1", cx);
        assert_eq!(front(&app, window, cx), 1);

        // Collapsing one leaves its header. Editing it needs the rest.
        click_on(window, "tile-card-collapse-1", cx);
        assert_eq!(drawn(bodies, cx), [true, false, true]);
        assert!(bounds(window, "tile-card-header-1", cx).is_some());
        act(window, EditInPlace, cx);
        assert_eq!(drawn(bodies, cx), [true; 3]);

        // As tabs, the window is as high as one of them, and then again as all.
        let height = frame(&app, 0, cx).geometry.height;
        act(window, ToggleTileLayout, cx);
        assert_eq!(drawn(bodies, cx), [false; 3]);
        assert!(bounds(window, "tile-tab-2", cx).is_some());
        assert_eq!(title(window, cx), "second");
        assert_eq!(f32::from(grant_resize(window, cx).height), height / 3.);
        act(window, ToggleTileLayout, cx);
        assert_eq!(f32::from(grant_resize(window, cx).height), height);
    }

    #[gpui_kit::test]
    fn the_window_is_rolled_up_and_moved_as_a_whole(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second"], GroupLayout::Tabs, cx);
        let own = app.state.read_with(cx, |state, _| {
            app.notes
                .iter()
                .map(|id| state.note(*id).expect("the note").geometry)
                .collect::<Vec<_>>()
        });
        act(window, ToggleTileShade, cx);
        grant_resize(window, cx);
        assert!(frame(&app, 0, cx).shaded && frame(&app, 1, cx).shaded);
        assert_eq!(
            title(window, cx),
            "first · second",
            "no tabs are there to see"
        );
        assert_eq!(bounds(window, "tile-tab-0", cx), None);

        resize(window, size(px(500.), px(36.)), cx);
        app.wait(Duration::from_secs(1), cx);
        act(window, ToggleTileShade, cx);
        assert_eq!(grant_resize(window, cx), size(px(500.), px(600.)));
        app.wait(Duration::from_secs(1), cx);
        let stored = app.other_process().tile_groups().expect("read");
        let geometry = stored.of(app.notes[0]).expect("the group").geometry;
        assert_eq!((geometry.width, geometry.height), (500., 600.));
        // What the notes say about their own tiles is for later.
        for (id, own) in app.notes.iter().zip(own) {
            assert_eq!(app.other_process().load(*id).expect("load").geometry, own);
        }
    }

    #[gpui_kit::test]
    fn a_window_that_its_note_has_left_stores_nothing_about_it(cx: &mut TestAppContext) {
        let app = TestApp::start(&["first", "second"], cx);
        let [first, second] = [0, 1].map(|index| app.open_tile(app.notes[index], cx));
        // Resized, which is not stored yet, when it goes into the other window.
        resize(second, size(px(700.), px(700.)), cx);
        join(&app, 0, &app.notes[1..], GroupLayout::Tabs, cx);
        app.wait(Duration::from_secs(1), cx);
        assert!(second.update(cx, |_, _, _| ()).is_err());
        assert_eq!(windows(&app, cx), [[0, 1]]);
        let NoteGeometry { width, height, .. } = frame(&app, 0, cx).geometry;
        let shown = grant_resize(first, cx);
        assert_eq!(shown, size(px(width), px(height)));
        assert!(width < 700.);
    }

    #[gpui_kit::test]
    fn a_tab_is_scrolled_as_far_as_before(cx: &mut TestAppContext) {
        let long = "a line\n\n".repeat(200);
        let (app, window) = start(&[&long, "second"], GroupLayout::Tabs, cx);
        let top = |cx: &mut TestAppContext| {
            view::<TileView>(window, cx).read_with(cx, |tile, cx| {
                let view = tile.cards[&app.notes[0]].view.read(cx);
                let top = view.list_state().logical_scroll_top();
                (top.item_ix, top.offset_in_item)
            })
        };
        let start = top(cx);
        let body = bounds(window, "tile-body", cx).expect("drawn").center();
        VisualTestContext::from_window(window, cx).simulate_event(ScrollEvent {
            position: body,
            delta: ScrollDelta::Pixels(point(px(0.), px(-300.))),
            modifiers: Modifiers::none(),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        let scrolled = top(cx);
        assert_ne!(scrolled, start);
        act(window, ShowNextTile, cx);
        act(window, ShowPreviousTile, cx);
        assert_eq!(front(&app, window, cx), 0);
        assert_eq!(top(cx), scrolled);
    }

    #[gpui_kit::test]
    fn linked_tiles_are_stacked_into_one_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["source", "linked", "links back", "closed", "other"], cx);
        app.state.update(cx, |state, cx| {
            state.toggle_note_link(app.notes[0], app.notes[1], cx);
            state.toggle_note_link(app.notes[2], app.notes[0], cx);
            state.toggle_note_link(app.notes[0], app.notes[3], cx);
        });
        let tiles = [0, 1, 2, 4].map(|index| app.open_tile(app.notes[index], cx));
        let messages = messages(&app, cx);
        cx.update_window(tiles[0], |_, window, _| window.activate_window())
            .expect("the window is open");
        let place = frame(&app, 1, cx).geometry;
        // On the way when the key is pressed.
        resize(tiles[1], size(px(400.), px(500.)), cx);
        press(tiles[0], "secondary-shift-k", cx);
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [vec![0, 1, 2], vec![4]]);
        assert_eq!(front(&app, tiles[0], cx), 0);
        assert!(messages.borrow().is_empty());
        press(tiles[0], "secondary-shift-k", cx);
        assert_eq!(messages.borrow().len(), 1, "all are there");

        press(tiles[0], "secondary-z", cx);
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [[0], [1], [2], [4]]);
        let stays_with_the_user = |cx: &mut TestAppContext| {
            assert_eq!(cx.update(|cx| cx.active_window()), Some(tiles[0]));
        };
        stays_with_the_user(cx);
        let back = frame(&app, 1, cx).geometry;
        assert_eq!((back.x, back.y), (place.x, place.y));
        assert_eq!((back.width, back.height), (400., 500.));
        press(tiles[0], "secondary-y", cx);
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [vec![0, 1, 2], vec![4]]);
        stays_with_the_user(cx);
    }

    #[gpui_kit::test]
    fn links_between_tiles_in_one_window_need_no_frame(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        app.state.update(cx, |state, cx| {
            state.toggle_note_link(app.notes[0], app.notes[1], cx);
            state.detach_tile(app.notes[2], None, cx);
        });
        cx.run_until_parked();
        let other = app.open_tile(app.notes[2], cx);
        cx.update_window(window, |_, window, _| window.activate_window())
            .expect("the window is open");
        cx.run_until_parked();
        assert_eq!(bounds(window, "link-frame", cx), None);

        // A link of the one that is not in front does count for a tile elsewhere.
        app.state.update(cx, |state, cx| {
            state.toggle_note_link(app.notes[2], app.notes[1], cx);
        });
        cx.update_window(other, |_, window, _| window.activate_window())
            .expect("the window is open");
        cx.run_until_parked();
        assert!(bounds(window, "link-frame", cx).is_some());
        assert_eq!(bounds(other, "link-frame", cx), None);
    }

    #[gpui_kit::test]
    fn all_controls_stay_in_the_window(cx: &mut TestAppContext) {
        let title = "A title that goes on and on. ".repeat(10);
        let body = format!("{title}\n- [ ] a task");
        let (app, window) = start(&[&body, &body, &body], GroupLayout::Stack, cx);
        let min = tile_unshaded_min_size(1.0).width;
        let within = |selector: &'static str, width: Pixels, cx: &mut TestAppContext| {
            let controls = bounds(window, selector, cx).expect("drawn");
            assert!(
                controls.left() >= px(0.) && controls.right() <= width,
                "{selector}: {controls:?} in {width:?}"
            );
        };
        for width in [min, px(260.), px(400.)] {
            resize(window, size(width, px(500.)), cx);
            within("title-bar-controls", width, cx);
            within("card-tools", width, cx);
        }
        act(window, ToggleTileLayout, cx);
        for width in [min, px(260.), px(400.)] {
            resize(window, size(width, px(500.)), cx);
            within("title-bar-controls", width, cx);
            within("tab-tools", width, cx);
            // The one in front can be seen, as far as there is room.
            act(window, ShowNextTile, cx);
            let index = front(&app, window, cx);
            let tab = ["tile-tab-0", "tile-tab-1", "tile-tab-2"][index];
            assert!(bounds(window, tab, cx).expect("drawn").left() < width - px(70.));
        }
        close(window, cx);
    }
}
