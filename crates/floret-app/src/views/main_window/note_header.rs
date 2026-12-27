//! The row above the text of a note: its title, and what can be done with the note.

use floret_core::i18n::TextKey;
use floret_core::model::Note;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{self, ActiveTheme as _, Selectable as _, Sizable as _, h_flex};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window, div,
    relative,
};

use super::MainWindow;
use crate::actions::{DeleteActiveNote, OpenAsTile, ShortcutId, TogglePinNote};
use crate::assets::Lucide;
use crate::text::tr;
use crate::theme::ui_rems;
use crate::views::color_orb::{PaletteSide, color_orb};
use crate::views::color_palette::{ColorTarget, Swatches};
use crate::views::note_actions;

impl MainWindow {
    pub(super) fn render_note_header(
        &self,
        note: &Note,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = note.id;
        let theme = cx.theme().clone();
        let tile_open = self.app.read(cx).windows.tile_windows.contains_key(&id);
        let target = ColorTarget::Note(id);
        let colors = if self.board.is_some() {
            // Next to a board, all of them would leave no room for the title.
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
                div().flex_1().min_w(ui_rems(48.)).child(
                    Input::new(&self.title.input)
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .child(colors)
            .child(
                note_actions::category_button(note, component::Size::Small, cx)
                    .max_w(relative(0.3)),
            )
            .child(
                Button::new("note-pin")
                    .icon(if note.pinned {
                        Lucide::PinOff
                    } else {
                        Lucide::Pin
                    })
                    .ghost()
                    .small()
                    .selected(note.pinned)
                    .tooltip(ShortcutId::MainPin.hint(
                        tr(
                            cx,
                            if note.pinned {
                                TextKey::Unpin
                            } else {
                                TextKey::Pin
                            },
                        ),
                        cx,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_toggle_pin(&TogglePinNote, window, cx);
                    })),
            )
            .child(
                Button::new("note-tile")
                    .icon(Lucide::StickyNote)
                    .ghost()
                    .small()
                    .selected(tile_open)
                    .tooltip(ShortcutId::MainTile.hint(
                        tr(
                            cx,
                            if tile_open {
                                TextKey::CloseTile
                            } else {
                                TextKey::PinAsTile
                            },
                        ),
                        cx,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_open_as_tile(&OpenAsTile, window, cx);
                    })),
            )
            .child(
                Button::new("note-copy")
                    .icon(Lucide::Clipboard)
                    .ghost()
                    .small()
                    .tooltip(ShortcutId::MainCopy.hint(tr(cx, TextKey::CopyMarkdown), cx))
                    .on_click(cx.listener(|this, _, _, cx| this.copy_active_markdown(cx))),
            )
            .child(
                Button::new("note-delete")
                    .debug_selector(|| "note-delete".into())
                    .icon(Lucide::Trash)
                    .ghost()
                    .small()
                    .tooltip(ShortcutId::MainDelete.hint(tr(cx, TextKey::DeleteNote), cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_delete(&DeleteActiveNote, window, cx);
                    })),
            )
            .children(self.close_beside_button(cx))
    }
}

#[cfg(test)]
mod tests {
    use floret_core::model::CategoryName;
    use gpui_kit::{TestAppContext, px, size};

    use crate::test_app::{TestApp, bounds, resize};
    use crate::views::main_window::layout::MIN_SIZE;

    #[gpui_kit::test]
    fn a_long_category_leaves_the_note_actions_in_the_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["a note"], cx);
        app.state.update(cx, |state, cx| {
            let longest = "category".repeat(CategoryName::MAX_CHARS / 8);
            assert!(state.set_note_category(app.notes[0], &longest, cx));
        });
        let window = app.open_main(cx);
        for width in [px(MIN_SIZE.width), px(800.), px(1080.)] {
            resize(window, size(width, px(MIN_SIZE.height)), cx);
            let last = bounds(window, "note-delete", cx).expect("drawn");
            assert!(last.right() <= width, "{last:?} in {width:?}");
        }
    }
}
