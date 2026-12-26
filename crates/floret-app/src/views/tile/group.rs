//! A window that the tiles of several notes share: below each other, or behind tabs.
//!
//! One of the notes is in front: that of the selected tab or, in a stack, the one that
//! the user turned to last. The shortcuts, the inline editor and the links at the bottom
//! are those of that note. The window itself, with its place, its layer and whether it is
//! rolled up, belongs to the group ([`TileGroup`]).
//!
//! Notes come into a window by the list that [`JoinTile`] opens, or all at once if they
//! are linked ([`stack_linked_tiles`]).

use floret_core::groups::{GroupLayout, Side, TileGroup};
use floret_core::i18n::TextKey;
use floret_core::markdown::TaskProgress;
use floret_core::model::{Note, NoteId};
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::text::TextViewState;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div, px,
};

use super::{BADGED_TITLE_WIDTH, TASK_BADGE_WIDTH, TileView, tool};
use crate::actions::{
    CloseAllTiles, DetachTile, JoinTile, ShortcutId, ShowNextTile, ShowPreviousTile,
    ToggleTileLayout,
};
use crate::assets::Lucide;
use crate::state::{AppState, FloretAppGlobal, TileFrame};
use crate::text::{AppText, tr, tr_app};
use crate::theme::{NotePalette, note_palette_for, ui_rems};
use crate::views::color_orb::{PaletteSide, color_orb};
use crate::views::color_palette::ColorTarget;
use crate::views::command_palette::PaletteContent;
use crate::views::note_text::NoteText;
use crate::views::tile_links::{link_arrow, shows_links};
use crate::views::tile_placement::place_beside;
use crate::views::widgets::{color_dot, task_progress_badge};

/// Sizes at 100 % UI scale.
const TAB_ROW_HEIGHT: f32 = 28.;
const TAB_MAX_WIDTH: f32 = 150.;
const CARD_HEADER_HEIGHT: f32 = 28.;
/// The buttons in the header of the card in front, with the space around them.
const CARD_TOOLS_WIDTH: f32 = 140.;
/// Rather than to show less of a note than this, with its header, a stack scrolls.
const CARD_MIN_HEIGHT: f32 = 104.;
/// Most tiles that are stacked because they are linked.
const MAX_STACKED: usize = 6;

/// What a window keeps of a note in it.
pub(super) struct Card {
    pub(super) text: NoteText,
    pub(super) progress: TaskProgress,
    /// How far the text is scrolled, among other things. Still the same when the user
    /// comes back from another tab.
    pub(super) view: Entity<TextViewState>,
    /// The same for the Markdown as it is written.
    pub(super) source_scroll: ScrollHandle,
    _view_changes: Subscription,
}

impl Card {
    fn new(cx: &mut Context<TileView>) -> Self {
        let view = cx.new(|cx| TextViewState::markdown("", cx));
        Self {
            text: NoteText::new(FloretAppGlobal::state(cx).read(cx)),
            progress: TaskProgress::default(),
            source_scroll: ScrollHandle::new(),
            _view_changes: cx.observe(&view, |_, _, cx| cx.notify()),
            view,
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

/// The notes linked with `source` that have a tile on the desktop, but not in the same
/// window. No more than fit into one stack with it.
pub(crate) fn stackable_tiles(source: NoteId, state: &AppState) -> Vec<NoteId> {
    let linked = state.linked_with(source).iter().map(|linked| linked.id);
    linked
        .filter(|id| state.windows.tile_windows.contains_key(id))
        .filter(|id| !state.tile_members(source).contains(id))
        .take(MAX_STACKED - 1)
        .collect()
}

/// Puts the [`stackable_tiles`] below the one of `source`, into its window.
pub(crate) fn stack_linked_tiles(source: NoteId, cx: &mut App) {
    let state = FloretAppGlobal::state(cx);
    let linked = stackable_tiles(source, state.read(cx));
    if !linked.is_empty() {
        let layout = Some(GroupLayout::Stack);
        state.update(cx, |state, cx| {
            state.join_tiles(source, &linked, layout, Side::After, source, cx);
        });
    }
}

/// The button that changes the layout of a window from `layout`: its icon and what it does.
fn layout_change(layout: GroupLayout) -> (Lucide, AppText) {
    match layout {
        GroupLayout::Stack => (Lucide::PanelTop, AppText::ShowAsTabs),
        GroupLayout::Tabs => (Lucide::Rows2, AppText::ShowAsStack),
    }
}

/// What can be done with the tile of `id`, for the menu of its title, its tab or its header.
fn tile_menu(
    menu: PopupMenu,
    tile: &WeakEntity<TileView>,
    id: NoteId,
    window: &Window,
    cx: &App,
) -> PopupMenu {
    type Act = fn(&mut TileView, NoteId, &mut Window, &mut Context<TileView>);
    let item = |text: &'static str, icon: Lucide, act: Act| {
        let tile = tile.clone();
        PopupMenuItem::new(text)
            .icon(Icon::new(icon))
            .on_click(move |_, window, cx| {
                let tile = tile.clone();
                // Once the menu is closed and has given the focus back.
                window.defer(cx, move |window, cx| {
                    tile.update(cx, |tile, cx| act(tile, id, window, cx)).ok();
                });
            })
    };
    let state = FloretAppGlobal::state(cx).read(cx);
    let layout = state.tile_group(id).map(TileGroup::layout);
    let can_stack = !stackable_tiles(id, state).is_empty();

    let menu = menu
        // Menus keep 8 px off the window's edges and have a border.
        .scrollable(true)
        .max_h(window.viewport_size().height - px(18.))
        .item(item(
            tr_app(cx, AppText::JoinTile),
            Lucide::Plus,
            TileView::choose_guest,
        ))
        .when(can_stack, |menu| {
            menu.item(
                PopupMenuItem::new(tr_app(cx, AppText::StackLinkedTiles))
                    .icon(Icon::new(Lucide::Rows2))
                    .on_click(move |_, _, cx| stack_linked_tiles(id, cx)),
            )
        })
        .when_some(layout, |menu, layout| {
            let (icon, text) = layout_change(layout);
            menu.item(item(tr_app(cx, text), icon, |tile, _, window, cx| {
                tile.toggle_layout(window, cx);
            }))
            .item(item(
                tr_app(cx, AppText::DetachTile),
                Lucide::SquareArrowOutUpRight,
                TileView::detach,
            ))
        })
        .separator()
        .item(item(
            tr_app(cx, AppText::LinkToNote),
            Lucide::Link,
            TileView::choose_link,
        ))
        .separator()
        .item(item(
            tr(cx, TextKey::CloseTile),
            Lucide::Close,
            TileView::close_note,
        ));
    let tile = tile.clone();
    menu.when(layout.is_some(), |menu| {
        menu.item(
            PopupMenuItem::new(tr_app(cx, AppText::CloseAllTiles)).on_click(
                move |_, window, cx| {
                    tile.update(cx, |tile, cx| tile.close(window, cx)).ok();
                },
            ),
        )
    })
}

impl TileView {
    /// The notes in this window, in their order.
    pub(super) fn members(&self, cx: &App) -> Vec<NoteId> {
        self.app.read(cx).tile_members(self.note_id).to_vec()
    }

    /// Brings what the window keeps of its notes up to date.
    pub(super) fn refresh_cards(&mut self, cx: &mut Context<Self>) {
        let notes = &self.contents.notes;
        self.cards.retain(|id, _| notes.contains(id));
        for id in notes {
            let card = self.cards.entry(*id).or_insert_with(|| Card::new(cx));
            let state = self.app.read(cx);
            if let Some(note) = state.note(*id)
                && card.text.set(Some(note.id), &note.body, state)
            {
                card.progress = floret_core::markdown::task_progress(&note.body);
            }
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
        let next = (index as isize + step).rem_euclid(members.len() as isize);
        self.bring_to_front(members[next as usize], window, cx);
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
    fn choose_guest(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(PaletteContent::JoinTile(id), window, cx);
    }

    fn choose_link(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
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
        self.save_bounds(window, cx);
        // A window with one note gets tabs: they leave it as large as it is.
        let is_alone = self.contents.layout.is_none();
        let layout = is_alone.then_some(GroupLayout::Tabs);
        self.app.update(cx, |state, cx| {
            state.join_tiles(host, &[guest], layout, Side::After, guest, cx);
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
    fn detach(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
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

    fn toggle_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(layout) = self.contents.layout.map(GroupLayout::toggled) else {
            return;
        };
        // The height that it gets is a multiple of the stored one, or a part of it.
        self.save_bounds(window, cx);
        let id = self.note_id;
        self.app.update(cx, |state, cx| {
            state.update_tile_group(id, |group| group.set_layout(layout), cx);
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

    /// Adds the menu of `id` to an element that stands for it, unless the window is
    /// rolled up: it has no room for a menu then.
    pub(super) fn with_menu(
        &self,
        element: Stateful<Div>,
        id: NoteId,
        shaded: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        if shaded {
            return element.into_any_element();
        }
        let tile = cx.weak_entity();
        element
            .context_menu(move |menu, window, cx| tile_menu(menu, &tile, id, window, cx))
            .into_any_element()
    }

    /// The buttons that only a window with several notes has.
    pub(super) fn group_tools(&self, layout: GroupLayout, cx: &mut Context<Self>) -> [Button; 2] {
        let hint = ShortcutId::TileJoin.hint(tr_app(cx, AppText::JoinTile), cx);
        let join =
            tool("tile-join", Lucide::Plus, hint).on_click(cx.listener(|this, _, window, cx| {
                this.choose_guest(this.note_id, window, cx);
            }));
        let (icon, text) = layout_change(layout);
        let hint = ShortcutId::TileLayout.hint(tr_app(cx, text), cx);
        let change = tool("tile-layout", icon, hint)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_layout(window, cx)));
        [join, change]
    }

    fn detach_tool(&self, id: NoteId, cx: &mut Context<Self>) -> Button {
        let hint = ShortcutId::TileDetach.hint(tr_app(cx, AppText::DetachTile), cx);
        tool("tile-detach", Lucide::SquareArrowOutUpRight, hint)
            .on_click(cx.listener(move |this, _, window, cx| this.detach(id, window, cx)))
    }

    /// Closes one of several notes.
    fn close_tool(&self, id: NoteId, cx: &mut Context<Self>) -> Button {
        let hint = ShortcutId::TileClose.hint(tr(cx, TextKey::CloseTile), cx);
        tool("tile-close-one", Lucide::Close, hint)
            .on_click(cx.listener(move |this, _, window, cx| this.close_note(id, window, cx)))
    }

    /// What the tab and the card of a note have in common: they show its links, a click
    /// turns to it, and the middle button closes it.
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
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    this.bring_to_front(id, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    this.close_note(id, window, cx);
                }),
            )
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
                    .children(self.group_tools(GroupLayout::Tabs, cx)),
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
                this.child(div().flex_none().child(self.close_tool(id, cx)))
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
            div()
                .id("card-body")
                .debug_selector(move || format!("tile-card-body-{index}"))
                .flex_1()
                .min_h_0()
                .when(!self.is_edited(id), |this| {
                    this.capture_any_mouse_down(cx.listener(
                        move |this, event: &MouseDownEvent, window, cx| {
                            this.on_body_mouse_down(id, event, window, cx);
                        },
                    ))
                })
                .child(self.render_body(note, window, cx))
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
        let has_room =
            has_room_for_progress(is_front, window.viewport_size().width, window.rem_size());
        let progress = self.cards.get(&id).map(|card| card.progress);
        let progress = progress.filter(|progress| progress.has_tasks() && has_room);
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
        let color = color_orb(target, note.color, PaletteSide::Below, window, cx);
        // Those of the others would only be in the way of their titles.
        let tools = is_front.then(|| {
            h_flex()
                .debug_selector(|| "card-tools".into())
                .flex_none()
                .gap_0p5()
                .children(self.note_tools(id, cx))
                .child(self.detach_tool(id, cx))
                .child(self.close_tool(id, cx))
        });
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
            .when_some(progress, |this, progress| {
                this.child(task_progress_badge(progress, palette, true, cx))
            })
            .children(tools);
        let header = self.stands_for(header, id, cx);
        self.with_menu(header, id, false, cx)
    }
}

/// Whether the header of a card in a window this wide has room for the badge with its tasks
/// next to the title.
fn has_room_for_progress(is_front: bool, window_width: Pixels, rem: Pixels) -> bool {
    let tools = if is_front {
        CARD_TOOLS_WIDTH
    } else {
        CARD_TOOLS_WIDTH / 2.
    };
    let needed = ui_rems(tools + TASK_BADGE_WIDTH + BADGED_TITLE_WIDTH);
    window_width >= needed.to_pixels(rem)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use floret_core::config::AppConfig;
    use floret_core::model::NoteGeometry;
    use floret_core::storage::NoteStore as _;
    use gpui_kit::{
        AnyWindowHandle, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
        point, size,
    };

    use super::*;
    use crate::actions::{CloseWindow, EditInPlace, ToggleTileShade};
    use crate::state::{AppEvent, TileUnit};
    use crate::test_app::{
        TestApp, act_and_type, bounds, click, close, grant_resize, resize, view,
    };
    use crate::views::tile::{hide_tile_windows, restore_tile_window, tile_unshaded_min_size};

    /// The app with a note for each body, the tiles of all of them in one window, and
    /// the first one in front.
    fn start(
        bodies: &[&str],
        layout: GroupLayout,
        cx: &mut TestAppContext,
    ) -> (TestApp, AnyWindowHandle) {
        let app = TestApp::start(bodies, cx);
        let window = app.open_tile(app.notes[0], cx);
        join(&app, 0, &app.notes[1..], layout, cx);
        assert_eq!(app.open_tile(app.notes[0], cx), window);
        resize(window, size(px(400.), px(600.)), cx);
        app.wait(Duration::from_secs(1), cx);
        (app, window)
    }

    fn join(
        app: &TestApp,
        host: usize,
        guests: &[NoteId],
        layout: GroupLayout,
        cx: &mut TestAppContext,
    ) {
        let host = app.notes[host];
        app.state.update(cx, |state, cx| {
            assert!(state.join_tiles(host, guests, Some(layout), Side::After, host, cx));
        });
        cx.run_until_parked();
    }

    /// Which notes have a tile in each window that is open, in their order.
    fn windows(app: &TestApp, cx: &TestAppContext) -> Vec<Vec<usize>> {
        app.state.read_with(cx, |state, _| {
            let index_of = |id: &NoteId| app.notes.iter().position(|note| note == id);
            let handles = state.windows.tile_handles();
            let mut windows: Vec<Vec<_>> = handles
                .iter()
                .map(|handle| {
                    let shown = state.windows.tile_windows.iter();
                    let shown = shown.filter(|(_, other)| *other == handle);
                    let first = shown.map(|(id, _)| *id).next().expect("a tile");
                    let members = state.tile_members(first).iter();
                    members.filter_map(index_of).collect()
                })
                .collect();
            windows.sort();
            windows
        })
    }

    /// The note that the window shows in front, as its index.
    fn front(app: &TestApp, window: AnyWindowHandle, cx: &mut TestAppContext) -> usize {
        let id = view::<TileView>(window, cx).read_with(cx, |tile, _| tile.note_id);
        let index = app.notes.iter().position(|note| *note == id);
        index.expect("one of the notes")
    }

    fn title(window: AnyWindowHandle, cx: &mut TestAppContext) -> String {
        view::<TileView>(window, cx).read_with(cx, |tile, _| tile.window_title.clone())
    }

    fn frame(app: &TestApp, index: usize, cx: &TestAppContext) -> TileFrame {
        let id = app.notes[index];
        let frame = app.state.read_with(cx, |state, _| state.tile_frame(id));
        frame.expect("the note")
    }

    fn click_on(window: AnyWindowHandle, selector: &'static str, cx: &mut TestAppContext) {
        let place = bounds(window, selector, cx).expect("drawn").center();
        click(window, place, cx);
        cx.run_until_parked();
    }

    fn act(window: AnyWindowHandle, action: impl gpui_kit::Action, cx: &mut TestAppContext) {
        cx.dispatch_action(window, action);
        cx.run_until_parked();
    }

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

    #[gpui_kit::test]
    fn hidden_windows_come_back_as_they_were(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        click_on(window, "tile-tab-1", cx);
        cx.update(hide_tile_windows);
        cx.run_until_parked();
        assert!(windows(&app, cx).is_empty() && cx.windows().is_empty());
        let stored = app.other_process().tile_groups().expect("read");
        let front_on_disk = stored.of(app.notes[0]).map(TileGroup::front);
        assert_eq!(front_on_disk, Some(app.notes[1]));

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
        cx.update(|cx| stack_linked_tiles(app.notes[0], cx));
        cx.run_until_parked();
        assert_eq!(windows(&app, cx), [vec![0, 1, 2], vec![4]]);
        assert_eq!(front(&app, tiles[0], cx), 0);
        let state = app
            .state
            .read_with(cx, |state, _| stackable_tiles(app.notes[0], state));
        assert!(state.is_empty(), "all are there");
    }

    #[gpui_kit::test]
    fn links_between_tiles_in_one_window_need_no_frame(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second", "third"], GroupLayout::Tabs, cx);
        app.state.update(cx, |state, cx| {
            let config = AppConfig {
                tile_links: true,
                ..state.config().clone()
            };
            assert!(state.save_config(&config, cx));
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
            controls
        };
        for width in [min, px(260.), px(400.)] {
            resize(window, size(width, px(500.)), cx);
            let of_window = within("title-bar-controls", width, cx);
            assert!(of_window.size.width + px(6.) <= px(super::super::HEADER_CONTROLS_WIDTH));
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
