//! The row above the text of a note: its title, and what can be done with the note.
//!
//! The title is what it is for, so the rest makes room for it: where there is not enough,
//! the colors go into a dot that opens, and the buttons into the menu at the end, which has
//! everything anyway.

use floret_core::i18n::TextKey;
use floret_core::model::Note;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::{self, ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    SharedString, Styled as _, Window, div, relative,
};

use super::MainWindow;
use crate::actions::{DeleteActiveNote, OpenAsTile, ShortcutId, TogglePinNote};
use crate::assets::Lucide;
use crate::text::{AppText, tr, tr_app};
use crate::theme::{px_at_100, ui_rems};
use crate::views::color_orb::{PaletteSide, color_orb};
use crate::views::color_palette::{ColorTarget, Swatches};
use crate::views::note_actions;
use crate::views::widgets::toggle_look;

/// How wide the row has to be, at 100 % UI scale, for these to be in it.
const ROOM_FOR_CATEGORY: f32 = 280.;
const ROOM_FOR_BUTTONS: f32 = 460.;
const ROOM_FOR_ALL_COLORS: f32 = 620.;
const ROOM_FOR_WORDS: f32 = 760.;

impl MainWindow {
    /// `width` is how much room there is.
    pub(super) fn render_note_header(
        &self,
        note: &Note,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = note.id;
        let theme = cx.theme().clone();
        let width = px_at_100(width, theme.font_size);
        let target = ColorTarget::Note(id);
        let colors = if width < ROOM_FOR_ALL_COLORS {
            let keys = ShortcutId::MainColor;
            color_orb(target, note.color, keys, PaletteSide::Below, window, cx).into_any_element()
        } else {
            let swatches = Swatches::new(note.color, 10., move |choice, window, cx| {
                target.choose(choice, window, cx);
            })
            .with_keys(ShortcutId::MainColor);
            // Two rows of dots, no higher than the title beside them. The latest of the
            // user's own colors and the button for another one go at their end.
            h_flex()
                .debug_selector(|| "all-colors".into())
                .flex_none()
                .gap_1()
                .child(swatches.presets(cx))
                .child(swatches.own(2, 3, cx))
                .into_any_element()
        };

        h_flex()
            .flex_none()
            .px_3()
            .py_1p5()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .debug_selector(|| "note-title".into())
                    .flex_1()
                    .min_w(ui_rems(48.))
                    .child(
                        Input::new(&self.title.input)
                            .appearance(false)
                            .bordered(false),
                    ),
            )
            .child(colors)
            .when(width >= ROOM_FOR_CATEGORY, |this| {
                this.child(
                    note_actions::category_button(note, component::Size::Small, cx)
                        .max_w(relative(0.3)),
                )
            })
            .when(width >= ROOM_FOR_BUTTONS, |this| {
                this.child(self.render_pin_button(note, cx))
            })
            .when(width >= ROOM_FOR_CATEGORY, |this| {
                this.child(self.render_tile_button(note, width >= ROOM_FOR_WORDS, cx))
            })
            .when(width >= ROOM_FOR_BUTTONS, |this| {
                let copy = ShortcutId::MainCopy.hint(tr(cx, TextKey::CopyMarkdown), cx);
                let delete = ShortcutId::MainDelete.hint(tr(cx, TextKey::DeleteNote), cx);
                this.child(
                    tool("note-copy", Lucide::Copy, copy)
                        .on_click(cx.listener(|this, _, _, cx| this.copy_active_markdown(cx))),
                )
                .child(
                    tool("note-delete", Lucide::Trash, delete)
                        .debug_selector(|| "note-delete".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.on_delete(&DeleteActiveNote, window, cx);
                        })),
                )
            })
            .child(
                div().debug_selector(|| "note-more".into()).child(
                    tool(
                        "note-more",
                        Lucide::Ellipsis,
                        tr_app(cx, AppText::MoreActions).into(),
                    )
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
                        note_actions::note_menu(menu, id, window, cx)
                    }),
                ),
            )
            .children(self.close_beside_button(cx))
    }

    fn render_pin_button(&self, note: &Note, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (icon, label) = if note.pinned {
            (Lucide::PinOff, TextKey::Unpin)
        } else {
            (Lucide::Pin, TextKey::Pin)
        };
        let hint = ShortcutId::MainPin.hint(tr(cx, label), cx);
        toggle_look(tool("note-pin", icon, hint), note.pinned).on_click(cx.listener(
            |this, _, window, cx| {
                this.on_toggle_pin(&TogglePinNote, window, cx);
            },
        ))
    }

    fn render_tile_button(
        &self,
        note: &Note,
        has_label: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let windows = &self.app.read(cx).windows;
        let is_open = windows.tile_windows.contains_key(&note.id);
        let label = if is_open {
            TextKey::CloseTile
        } else {
            TextKey::PinAsTile
        };
        let hint = ShortcutId::MainTile.hint(tr(cx, label), cx);
        toggle_look(tool("note-tile", Lucide::StickyNote, hint), is_open)
            .when(has_label, |this| this.label(tr_app(cx, AppText::TileBadge)))
            .on_click(cx.listener(|this, _, window, cx| {
                this.on_open_as_tile(&OpenAsTile, window, cx);
            }))
    }
}

fn tool(id: &'static str, icon: Lucide, hint: SharedString) -> Button {
    Button::new(id).icon(icon).ghost().small().tooltip(hint)
}

#[cfg(test)]
mod tests {
    use floret_core::model::CategoryName;
    use gpui_kit::{TestAppContext, px, size};

    use crate::test_app::{TestApp, bounds, resize};
    use crate::views::main_window::layout::MIN_SIZE;

    #[gpui_kit::test]
    fn the_buttons_are_in_the_window_and_leave_room_for_the_title(cx: &mut TestAppContext) {
        let app = TestApp::start(&["a note"], cx);
        app.state.update(cx, |state, cx| {
            let longest = "category".repeat(CategoryName::MAX_CHARS / 8);
            assert!(state.file_notes(&[app.notes[0]], &longest, cx));
        });
        let window = app.open_main(cx);
        for scale in [1., 1.5, 2.] {
            app.zoom(scale, cx);
            for width in [MIN_SIZE.width, 800., 1080., 1600.] {
                resize(window, size(px(width), px(MIN_SIZE.height)), cx);
                let last = bounds(window, "note-more", cx).expect("drawn");
                let title = bounds(window, "note-title", cx).expect("drawn");
                let place = format!("{width} at {scale}: {title:?} {last:?}");
                assert!(last.right() <= px(width), "{place}");
                assert!(title.size.width >= px(60. * scale), "{place}");
            }
        }
    }

    #[gpui_kit::test]
    fn what_there_is_room_for_is_there(cx: &mut TestAppContext) {
        let app = TestApp::start(&["a note"], cx);
        let window = app.open_main(cx);
        for (width, shown) in [
            (
                1080.,
                ["note-category", "note-delete", "all-colors"].as_slice(),
            ),
            (860., &["note-category", "note-delete"]),
            (640., &["note-category"]),
        ] {
            resize(window, size(px(width), px(600.)), cx);
            for part in ["note-category", "note-delete", "all-colors"] {
                let is_there = bounds(window, part, cx).is_some();
                assert_eq!(is_there, shown.contains(&part), "{part} at {width}");
            }
        }
    }
}
