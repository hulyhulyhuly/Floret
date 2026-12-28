//! What can be done with a tile, as a menu: a right click on its title, its text, its tab or
//! its header in a stack opens it, and the button that a header has when there is no room for
//! all of the others.
//!
//! Menus are drawn in the window, and most tiles are lower than this one. It scrolls, so what
//! is needed most comes first, and it cannot have further menus in it.

use floret_core::groups::TileGroup;
use floret_core::i18n::TextKey;
use floret_core::model::NoteId;
use gpui_kit::base::TextSelection;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, Anchor, AnyElement, App, Context, DismissEvent, Div, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Size, Stateful, Styled as _, WeakEntity, Window, div,
    px, size,
};

use super::TileView;
use super::group::{layout_change, stackable_tiles};
use super::header::tool;
use crate::actions::{
    CloseAllTiles, CloseWindow, CopyMarkdown, DeleteActiveNote, DetachTile, JoinTile, LinkToNote,
    OpenInMainWindow, ShortcutId, StackLinkedTiles, ToggleAlwaysAtBottom, ToggleAlwaysOnTop,
    ToggleEditInPlace, ToggleTileLayout, ToggleTileShade,
};
use crate::assets::Lucide;
use crate::state::{FloretAppGlobal, TileLayer};
use crate::text::{AppText, tr, tr_app};
use crate::theme::{current_ui_scale, scaled_px, ui_rems};
use crate::views::color_palette::{ColorTarget, PRESET_COLUMNS, Swatches};
use crate::views::note_actions;

/// Of the colors to choose from, at 100 % UI scale.
const DOT_DIAMETER: f32 = 14.;
/// Least width of a menu, at 100 % UI scale, that has room for the keys, too.
const MIN_WIDTH_WITH_KEYS: f32 = 280.;

/// The most room that a menu has in `window`, which it cannot leave.
fn room_for_menu(window: &Window) -> Size<Pixels> {
    // Menus keep 8 px off the window's edges and have a border.
    window.viewport_size() - size(px(18.), px(18.))
}

/// Lets `menu` scroll if the window is too small for it.
pub(crate) fn fitted_menu(menu: PopupMenu, window: &Window) -> PopupMenu {
    let room = room_for_menu(window);
    menu.scrollable(true).max_w(room.width).max_h(room.height)
}

/// Whether a menu in `window` can show the keys of its entries.
pub(crate) fn has_room_for_keys(window: &Window, cx: &App) -> bool {
    room_for_menu(window).width >= scaled_px(MIN_WIDTH_WITH_KEYS, current_ui_scale(cx))
}

type Act = fn(&mut TileView, NoteId, &mut Window, &mut Context<TileView>);

/// The entries of a menu, which are about the tile of `id` in the window of `tile`.
struct TileMenu {
    tile: WeakEntity<TileView>,
    id: NoteId,
    shows_keys: bool,
}

impl TileMenu {
    /// An entry that does `act`, and shows the key of `action`, which does the same with the
    /// tile in front.
    fn item(
        &self,
        text: &'static str,
        icon: Lucide,
        action: impl Action,
        act: Act,
    ) -> PopupMenuItem {
        let (tile, id) = (self.tile.clone(), self.id);
        let item = PopupMenuItem::new(text)
            .icon(Icon::new(icon))
            .on_click(move |_, window, cx| {
                let tile = tile.clone();
                // Once the menu is closed and has given the focus back.
                window.defer(cx, move |window, cx| {
                    tile.update(cx, |tile, cx| act(tile, id, window, cx)).ok();
                });
            });
        if self.shows_keys {
            item.action(Box::new(action))
        } else {
            item
        }
    }

    /// What is done most: to write, to get the text, and to tidy up a list of tasks.
    fn note_items(&self, menu: PopupMenu, window: &mut Window, cx: &mut App) -> PopupMenu {
        let is_edited = self
            .tile
            .read_with(cx, |tile, _| tile.is_edited(self.id))
            .unwrap_or_default();
        let (edit, icon) = if is_edited {
            (AppText::DoneEditing, Lucide::Check)
        } else {
            (AppText::EditInPlace, Lucide::Pencil)
        };
        let selected = TextSelection::selected_text(window, cx);
        let copy = if selected.trim().is_empty() {
            let text = tr(cx, TextKey::CopyMarkdown);
            self.item(text, Lucide::Copy, CopyMarkdown, |_, id, _, cx| {
                note_actions::copy_note(id, cx);
            })
        } else {
            PopupMenuItem::new(tr_app(cx, AppText::CopySelection))
                .icon(Icon::new(Lucide::Copy))
                .on_click(move |_, _, cx| note_actions::copy_text(&selected, cx))
        };
        menu.item(self.item(
            tr_app(cx, edit),
            icon,
            ToggleEditInPlace,
            |tile, id, window, cx| {
                tile.bring_to_front(id, window, cx);
                tile.toggle_editing(window, cx);
            },
        ))
        .item(self.item(
            tr_app(cx, AppText::OpenInMainWindow),
            Lucide::AppWindow,
            OpenInMainWindow,
            |tile, id, _, cx| tile.open_in_main(id, cx),
        ))
        .item(copy)
        .when(note_actions::has_done_tasks(self.id, cx), |menu| {
            note_actions::done_task_items(menu, self.id, cx)
        })
    }

    /// The colors to click on. There are keys for them that need no menu, so the arrow keys
    /// pass over them.
    fn color_item(&self, cx: &mut Context<PopupMenu>) -> PopupMenuItem {
        let (tile, target) = (self.tile.clone(), ColorTarget::Note(self.id));
        let menu = cx.weak_entity();
        let label = tr(cx, TextKey::ColorLabel);
        PopupMenuItem::element(move |_, cx| {
            let (tile, menu) = (tile.clone(), menu.clone());
            let current = target.color(cx).unwrap_or_default();
            let swatches = Swatches::new(current, DOT_DIAMETER, move |choice, window, cx| {
                // As after any other choice, the menu closes and the tile has the focus.
                menu.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
                tile.update(cx, |tile, cx| window.focus(&tile.focus_handle, cx))
                    .ok();
                target.choose(choice, window, cx);
            });
            let swatches = swatches.with_keys(ShortcutId::TileColor);
            v_flex()
                .py(ui_rems(3.))
                .gap(ui_rems(3.))
                .child(swatches.presets(cx))
                // With the button for another one, that is one row.
                .child(swatches.own(PRESET_COLUMNS, PRESET_COLUMNS - 1, cx))
        })
        .accessibility_label(label)
        .disabled(true)
    }

    /// What becomes of the window.
    fn window_items(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        let state = FloretAppGlobal::state(cx).read(cx);
        let layer = state.tile_frame(self.id).map(|frame| frame.layer);
        // An entry with a check mark would have a long menu open there.
        let icon = |is_on: bool, icon: Lucide| if is_on { Lucide::Check } else { icon };
        let capabilities = floret_platform::window_ext::WindowCapabilities::current();
        menu.when(capabilities.always_on_top, |menu| {
            menu.item(self.item(
                tr(cx, TextKey::AlwaysOnTop),
                icon(layer == Some(TileLayer::AlwaysOnTop), Lucide::BringToFront),
                ToggleAlwaysOnTop,
                |tile, _, _, cx| tile.toggle_on_top(cx),
            ))
        })
        .when(capabilities.desktop_layer, |menu| {
            menu.item(self.item(
                tr_app(cx, AppText::AlwaysAtBottom),
                icon(layer == Some(TileLayer::Desktop), Lucide::SendToBack),
                ToggleAlwaysAtBottom,
                |tile, _, _, cx| tile.toggle_at_bottom(cx),
            ))
        })
        .item(self.item(
            tr_app(cx, AppText::RollUpTile),
            Lucide::ChevronUp,
            ToggleTileShade,
            |tile, _, window, cx| tile.toggle_shaded(window, cx),
        ))
    }

    /// What brings the note together with others.
    fn company_items(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        let id = self.id;
        let state = FloretAppGlobal::state(cx).read(cx);
        let layout = state.tile_group(id).map(TileGroup::layout);
        let can_stack = !stackable_tiles(id, state).is_empty();
        menu.item(self.item(
            tr_app(cx, AppText::LinkToNote),
            Lucide::Link,
            LinkToNote,
            TileView::choose_link,
        ))
        .item(self.item(
            tr_app(cx, AppText::JoinTile),
            Lucide::Plus,
            JoinTile,
            TileView::choose_guest,
        ))
        .when(can_stack, |menu| {
            menu.item(self.item(
                tr_app(cx, AppText::StackLinkedTiles),
                Lucide::Rows2,
                StackLinkedTiles,
                TileView::stack_linked,
            ))
        })
        .when_some(layout, |menu, layout| {
            let (icon, text) = layout_change(layout);
            menu.item(self.item(
                tr_app(cx, text),
                icon,
                ToggleTileLayout,
                |tile, _, window, cx| tile.toggle_layout(window, cx),
            ))
            .item(self.item(
                tr_app(cx, AppText::DetachTile),
                Lucide::SquareArrowOutUpRight,
                DetachTile,
                TileView::detach,
            ))
        })
    }

    /// What takes the tile away.
    fn last_items(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        let state = FloretAppGlobal::state(cx).read(cx);
        let is_group = state.tile_group(self.id).is_some();
        menu.item(self.item(
            tr(cx, TextKey::CloseTile),
            Lucide::Close,
            CloseWindow,
            TileView::close_note,
        ))
        .when(is_group, |menu| {
            menu.item(self.item(
                tr_app(cx, AppText::CloseAllTiles),
                Lucide::Close,
                CloseAllTiles,
                |tile, _, window, cx| tile.close(window, cx),
            ))
        })
        .item(
            self.item(
                tr(cx, TextKey::DeleteNote),
                Lucide::Trash,
                DeleteActiveNote,
                |_, id, window, cx| note_actions::confirm_delete_notes(vec![id], window, cx),
            )
            .danger(),
        )
    }

    fn build(
        tile: WeakEntity<TileView>,
        id: NoteId,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let this = Self {
            tile,
            id,
            shows_keys: has_room_for_keys(window, cx),
        };
        let menu = fitted_menu(menu, window);
        let menu = this.note_items(menu, window, cx).separator();
        let menu = menu.item(this.color_item(cx)).separator();
        let menu = this.window_items(menu, cx).separator();
        let menu = this.company_items(menu, cx).separator();
        this.last_items(menu, cx)
    }
}

impl TileView {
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
            .context_menu(move |menu, window, cx| {
                TileMenu::build(tile.clone(), id, menu, window, cx)
            })
            .into_any_element()
    }

    /// The button that opens the menu of `id`.
    pub(super) fn menu_tool(&self, id: NoteId, cx: &Context<Self>) -> impl IntoElement + use<> {
        let tile = cx.weak_entity();
        let hint = tr_app(cx, AppText::MoreActions).into();
        div().debug_selector(|| "tile-more".into()).child(
            tool("tile-more", Lucide::Ellipsis, hint)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
                    TileMenu::build(tile.clone(), id, menu, window, cx)
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use floret_core::groups::GroupLayout;
    use floret_core::model::NoteColor;
    use gpui_kit::{
        AnyWindowHandle, Modifiers, MouseButton, TestAppContext, VisualTestContext, point,
    };

    use super::*;
    use crate::test_app::{TestApp, bounds, click, point_at, press, resize, view};
    use crate::views::tile::testing::{front, start};

    fn right_click(window: AnyWindowHandle, selector: &'static str, cx: &mut TestAppContext) {
        let place = bounds(window, selector, cx).expect("drawn");
        // Not on one of the buttons, which keep it to themselves.
        let at = point(place.center().x, place.top() + px(12.));
        let mut window = VisualTestContext::from_window(window, cx);
        window.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        window.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    /// Does what the first entry of the open menu says, or the last one if `key` is "up".
    fn choose(window: AnyWindowHandle, key: &str, cx: &mut TestAppContext) {
        // Off the menu, where the pointer is on an entry already.
        point_at(window, point(px(2.), px(2.)), cx);
        press(window, key, cx);
        press(window, "enter", cx);
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn title_and_text_have_the_same_menu(cx: &mut TestAppContext) {
        let app = TestApp::start(&["# Trip\n\nPack the bags"], cx);
        let window = app.open_tile(app.notes[0], cx);
        resize(window, size(px(320.), px(500.)), cx);
        let tile = view::<TileView>(window, cx);
        let is_editing = |cx: &mut TestAppContext| tile.read_with(cx, |tile, _| tile.is_editing());
        for part in ["tile-title", "tile-body"] {
            right_click(window, part, cx);
            choose(window, "down", cx);
            assert!(is_editing(cx), "{part}");
            press(window, "escape", cx);
            assert!(!is_editing(cx));
        }

        right_click(window, "tile-body", cx);
        choose(window, "up", cx);
        let yes = bounds(window, "answer-yes", cx).expect("asks first");
        click(window, yes.center(), cx);
        cx.run_until_parked();
        let is_there = |state: &crate::state::AppState| state.note(app.notes[0]).is_some();
        assert!(!app.state.read_with(cx, |state, _| is_there(state)));
    }

    #[gpui_kit::test]
    fn what_is_done_can_be_cleared_in_the_menu(cx: &mut TestAppContext) {
        let app = TestApp::start(&["- [x] pack\n- [ ] go"], cx);
        let window = app.open_tile(app.notes[0], cx);
        resize(window, size(px(320.), px(500.)), cx);
        right_click(window, "tile-body", cx);
        point_at(window, point(px(2.), px(2.)), cx);
        // Behind those to edit, to open and to copy.
        for _ in 0..3 {
            press(window, "down", cx);
        }
        choose(window, "down", cx);
        assert_eq!(app.body_on_disk(app.notes[0]), "- [ ] go");
    }

    #[gpui_kit::test]
    fn a_color_is_chosen_in_the_menu(cx: &mut TestAppContext) {
        let app = TestApp::start(&["first"], cx);
        let window = app.open_tile(app.notes[0], cx);
        resize(window, size(px(320.), px(500.)), cx);
        right_click(window, "tile-body", cx);
        let color = NoteColor::PRESETS[3];
        let selector: &'static str = format!("swatch-{color}").leak();
        let swatch = bounds(window, selector, cx).expect("drawn");
        click(window, swatch.center(), cx);
        cx.run_until_parked();
        let current = app.state.read_with(cx, |state, _| {
            state.note(app.notes[0]).expect("the note").color
        });
        assert_eq!(current, color);
        assert_eq!(bounds(window, selector, cx), None, "the menu is closed");
        // And the keys are those of the tile again.
        press(window, "enter", cx);
        let tile = view::<TileView>(window, cx);
        assert!(tile.read_with(cx, |tile, _| tile.is_editing()));
    }

    #[gpui_kit::test]
    fn the_menu_of_another_note_in_a_stack_is_about_that_one(cx: &mut TestAppContext) {
        let (app, window) = start(&["first", "second"], GroupLayout::Stack, cx);
        right_click(window, "tile-card-header-1", cx);
        choose(window, "down", cx);
        assert_eq!(front(&app, window, cx), 1);
        let tile = view::<TileView>(window, cx);
        assert!(tile.read_with(cx, |tile, _| tile.is_edited(app.notes[1])));
    }

    #[gpui_kit::test]
    fn a_narrow_tile_has_a_button_for_the_menu(cx: &mut TestAppContext) {
        let app = TestApp::start(&["a title that is not short"], cx);
        let window = app.open_tile(app.notes[0], cx);
        resize(window, size(px(220.), px(300.)), cx);
        let button = bounds(window, "tile-more", cx).expect("drawn");
        click(window, button.center(), cx);
        cx.run_until_parked();
        choose(window, "down", cx);
        let tile = view::<TileView>(window, cx);
        assert!(tile.read_with(cx, |tile, _| tile.is_editing()));
    }
}
