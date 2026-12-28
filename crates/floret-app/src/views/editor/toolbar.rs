//! The buttons above the text. They are one stop for Tab, or it would be a long way from
//! the title to the text.

use floret_core::i18n::TextKey;
use floret_core::markdown::{FormatAction, heading_level};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::{
    AnyElement, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, div, px,
};

use super::NoteEditorPane;
use crate::actions::{PasteImage, ShortcutId};
use crate::assets::Lucide;
use crate::text::{AppText, tr, tr_app, tr_app_fmt};
use crate::theme::ui_rems;

#[derive(Clone, Copy)]
enum Tool {
    Format {
        id: &'static str,
        icon: Lucide,
        label: TextKey,
        action: FormatAction,
        keys: Option<ShortcutId>,
    },
    /// A menu with the levels that a heading can have.
    Headings,
    InsertImage,
    PasteImage,
}

impl Tool {
    const fn format(
        id: &'static str,
        icon: Lucide,
        label: TextKey,
        action: FormatAction,
        keys: ShortcutId,
    ) -> Self {
        Self::Format {
            id,
            icon,
            label,
            action,
            keys: Some(keys),
        }
    }
}

/// The buttons in their order, with a line between the groups.
const GROUPS: [&[Tool]; 3] = [
    &[
        Tool::format(
            "fmt-bold",
            Lucide::Bold,
            TextKey::FormatBold,
            FormatAction::Bold,
            ShortcutId::Bold,
        ),
        Tool::format(
            "fmt-italic",
            Lucide::Italic,
            TextKey::FormatItalic,
            FormatAction::Italic,
            ShortcutId::Italic,
        ),
        Tool::format(
            "fmt-strike",
            Lucide::Strikethrough,
            TextKey::FormatStrikethrough,
            FormatAction::Strikethrough,
            ShortcutId::Strikethrough,
        ),
        Tool::format(
            "fmt-code",
            Lucide::Code,
            TextKey::FormatInlineCode,
            FormatAction::InlineCode,
            ShortcutId::InlineCode,
        ),
    ],
    &[
        Tool::Headings,
        Tool::format(
            "fmt-bullet",
            Lucide::List,
            TextKey::FormatBulletList,
            FormatAction::BulletList,
            ShortcutId::BulletList,
        ),
        Tool::format(
            "fmt-ordered",
            Lucide::ListOrdered,
            TextKey::FormatOrderedList,
            FormatAction::OrderedList,
            ShortcutId::OrderedList,
        ),
        Tool::format(
            "fmt-task",
            Lucide::ListTodo,
            TextKey::FormatTaskList,
            FormatAction::TaskList,
            ShortcutId::TaskList,
        ),
        Tool::format(
            "fmt-quote",
            Lucide::Quote,
            TextKey::FormatBlockquote,
            FormatAction::Blockquote,
            ShortcutId::Blockquote,
        ),
        Tool::format(
            "fmt-code-block",
            Lucide::SquareCode,
            TextKey::FormatCodeBlock,
            FormatAction::CodeBlock,
            ShortcutId::CodeBlock,
        ),
    ],
    &[
        Tool::format(
            "fmt-link",
            Lucide::Link,
            TextKey::FormatLink,
            FormatAction::Link,
            ShortcutId::Link,
        ),
        Tool::Format {
            id: "fmt-table",
            icon: Lucide::Table,
            label: TextKey::FormatTable,
            action: FormatAction::Table,
            keys: None,
        },
        Tool::Format {
            id: "fmt-section",
            icon: Lucide::ListCollapse,
            label: TextKey::FormatSection,
            action: FormatAction::Section,
            keys: None,
        },
        Tool::InsertImage,
        Tool::PasteImage,
    ],
];

impl NoteEditorPane {
    pub(super) fn render_toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = GROUPS.iter().map(|group| group.len()).sum();
        let mut handles = self.toolbar_keys.handles(count, cx).into_iter();
        let mut bar = h_flex()
            .id("format-toolbar")
            .debug_selector(|| "format-toolbar".into())
            .flex_none()
            .flex_wrap()
            .gap_0p5()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .on_key_down(cx.listener(|this, event, window, cx| {
                if this.toolbar_keys.on_key_down(event, window, cx).is_some() {
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        for (index, group) in GROUPS.iter().enumerate() {
            if index > 0 {
                let line = div().flex_none().w(px(1.)).h(ui_rems(16.)).mx_1();
                bar = bar.child(line.bg(cx.theme().border));
            }
            for (tool, focus) in group.iter().zip(handles.by_ref()) {
                bar = bar.child(render_tool(*tool, &focus, cx));
            }
        }
        bar
    }
}

fn render_tool(tool: Tool, focus: &FocusHandle, cx: &Context<NoteEditorPane>) -> AnyElement {
    let button = |id: &'static str, icon: Lucide, hint: SharedString| {
        Button::new(id)
            .icon(icon)
            .ghost()
            .xsmall()
            .tooltip(hint)
            .track_focus(focus)
            .tab_stop(focus.tab_stop)
    };
    match tool {
        Tool::Format {
            id,
            icon,
            label,
            action,
            keys,
        } => {
            let label = tr(cx, label);
            let hint = match keys {
                Some(keys) => keys.hint(label, cx),
                None => label.into(),
            };
            button(id, icon, hint)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.apply_format(action, window, cx)),
                )
                .into_any_element()
        }
        Tool::Headings => {
            // The key is for the level that most headings in a note have.
            let hint = ShortcutId::Heading.hint(tr(cx, TextKey::FormatHeading), cx);
            let button = button("fmt-heading", Lucide::Heading, hint);
            with_heading_menu(button, cx).into_any_element()
        }
        Tool::InsertImage => {
            let hint = ShortcutId::InsertImage.hint(tr_app(cx, AppText::InsertImage), cx);
            button("fmt-image", Lucide::ImagePlus, hint)
                .on_click(cx.listener(|this, _, window, cx| this.pick_image(window, cx)))
                .into_any_element()
        }
        Tool::PasteImage => {
            let hint = ShortcutId::PasteImage.hint(tr_app(cx, AppText::PasteImage), cx);
            button("fmt-paste-image", Lucide::ClipboardPaste, hint)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.on_paste_image(&PasteImage, window, cx);
                }))
                .into_any_element()
        }
    }
}

fn with_heading_menu(button: Button, cx: &Context<NoteEditorPane>) -> impl IntoElement + use<> {
    let pane = cx.entity().downgrade();
    button.dropdown_menu(move |menu, _, cx| {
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

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, px, size};

    use crate::actions::{FocusTitle, SaveNote};
    use crate::test_app::{TestApp, act_and_type, bounds, press, resize};

    #[gpui_kit::test]
    fn tab_soon_leads_from_the_title_to_the_text(cx: &mut TestAppContext) {
        let app = TestApp::start(&["text"], cx);
        let window = app.open_main(cx);
        act_and_type(window, FocusTitle, "", cx);
        let mut keys = 0;
        while app.body_on_disk(app.notes[0]) == "text" {
            assert!(keys < 12, "it takes too long");
            press(window, "tab", cx);
            cx.run_until_parked();
            cx.simulate_input(window, "x");
            cx.dispatch_action(window, SaveNote);
            cx.run_until_parked();
            keys += 1;
        }
    }

    #[gpui_kit::test]
    fn all_buttons_are_in_the_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["text"], cx);
        let window = app.open_main(cx);
        let height = |width: f32, scale: f32, cx: &mut TestAppContext| {
            app.zoom(scale, cx);
            resize(window, size(px(width), px(600.)), cx);
            let bar = bounds(window, "format-toolbar", cx).expect("drawn");
            assert!(bar.right() <= px(width));
            bar.size.height / scale
        };
        let one_row = height(1600., 1., cx);
        assert!(height(640., 2., cx) > one_row * 1.5, "they need two");
    }
}
