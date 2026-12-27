//! The buttons above the text.

use floret_core::i18n::TextKey;
use floret_core::markdown::{FormatAction, heading_level};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, div, px,
};

use super::NoteEditorPane;
use crate::actions::{PasteImage, ShortcutId};
use crate::assets::Lucide;
use crate::text::{AppText, tr, tr_app, tr_app_fmt};
use crate::theme::ui_rems;

impl NoteEditorPane {
    /// The levels of headings. The key is for the one that most headings in a note have.
    fn render_heading_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pane = cx.entity().downgrade();
        let label = tr(cx, TextKey::FormatHeading);
        Button::new("fmt-heading")
            .icon(Lucide::Heading)
            .ghost()
            .xsmall()
            .tooltip(ShortcutId::Heading.hint(label, cx))
            .dropdown_menu(move |menu, _, cx| {
                let current = pane.read_with(cx, |pane, cx| {
                    heading_level(&pane.text(cx), pane.editor.state.read(cx).cursor())
                });
                let current = current.ok().flatten();
                (1..=6).fold(menu, |menu, level| {
                    let pane = pane.clone();
                    let label = tr_app_fmt(cx, AppText::HeadingLevel, &[("level", &level)]);
                    let item = PopupMenuItem::new(label).checked(current == Some(level));
                    menu.item(item.on_click(move |_, window, cx| {
                        let action = FormatAction::Heading(level);
                        pane.update(cx, |pane, cx| pane.apply_format(action, window, cx))
                            .ok();
                    }))
                })
            })
    }

    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let format_button = |id: &'static str,
                             icon: Lucide,
                             key: TextKey,
                             action: FormatAction,
                             shortcut: Option<ShortcutId>,
                             cx: &mut Context<Self>| {
            let label = tr(cx, key);
            let tooltip = match shortcut {
                Some(shortcut) => shortcut.hint(label, cx),
                None => label.into(),
            };
            Button::new(id)
                .icon(icon)
                .ghost()
                .xsmall()
                .tooltip(tooltip)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.apply_format(action, window, cx)),
                )
        };
        let separator = |cx: &Context<Self>| {
            div()
                .flex_none()
                .w(px(1.))
                .h(ui_rems(16.))
                .mx_1()
                .bg(cx.theme().border)
        };
        h_flex()
            .id("format-toolbar")
            .flex_none()
            .gap_0p5()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .overflow_x_hidden()
            .child(format_button(
                "fmt-bold",
                Lucide::Bold,
                TextKey::FormatBold,
                FormatAction::Bold,
                Some(ShortcutId::Bold),
                cx,
            ))
            .child(format_button(
                "fmt-italic",
                Lucide::Italic,
                TextKey::FormatItalic,
                FormatAction::Italic,
                Some(ShortcutId::Italic),
                cx,
            ))
            .child(format_button(
                "fmt-strike",
                Lucide::Strikethrough,
                TextKey::FormatStrikethrough,
                FormatAction::Strikethrough,
                Some(ShortcutId::Strikethrough),
                cx,
            ))
            .child(format_button(
                "fmt-code",
                Lucide::Code,
                TextKey::FormatInlineCode,
                FormatAction::InlineCode,
                Some(ShortcutId::InlineCode),
                cx,
            ))
            .child(separator(cx))
            .child(self.render_heading_menu(cx))
            .child(format_button(
                "fmt-bullet",
                Lucide::List,
                TextKey::FormatBulletList,
                FormatAction::BulletList,
                Some(ShortcutId::BulletList),
                cx,
            ))
            .child(format_button(
                "fmt-ordered",
                Lucide::ListOrdered,
                TextKey::FormatOrderedList,
                FormatAction::OrderedList,
                Some(ShortcutId::OrderedList),
                cx,
            ))
            .child(format_button(
                "fmt-task",
                Lucide::ListTodo,
                TextKey::FormatTaskList,
                FormatAction::TaskList,
                Some(ShortcutId::TaskList),
                cx,
            ))
            .child(format_button(
                "fmt-quote",
                Lucide::Quote,
                TextKey::FormatBlockquote,
                FormatAction::Blockquote,
                Some(ShortcutId::Blockquote),
                cx,
            ))
            .child(format_button(
                "fmt-code-block",
                Lucide::SquareCode,
                TextKey::FormatCodeBlock,
                FormatAction::CodeBlock,
                Some(ShortcutId::CodeBlock),
                cx,
            ))
            .child(separator(cx))
            .child(format_button(
                "fmt-link",
                Lucide::Link,
                TextKey::FormatLink,
                FormatAction::Link,
                Some(ShortcutId::Link),
                cx,
            ))
            .child(format_button(
                "fmt-table",
                Lucide::Table,
                TextKey::FormatTable,
                FormatAction::Table,
                None,
                cx,
            ))
            .child(
                Button::new("fmt-image")
                    .icon(Lucide::ImagePlus)
                    .ghost()
                    .xsmall()
                    .tooltip(ShortcutId::InsertImage.hint(tr_app(cx, AppText::InsertImage), cx))
                    .on_click(cx.listener(|this, _, window, cx| this.pick_image(window, cx))),
            )
            .child(
                Button::new("fmt-paste-image")
                    .icon(Lucide::ClipboardPaste)
                    .ghost()
                    .xsmall()
                    .tooltip(ShortcutId::PasteImage.hint(tr_app(cx, AppText::PasteImage), cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_paste_image(&PasteImage, window, cx);
                    })),
            )
    }
}
