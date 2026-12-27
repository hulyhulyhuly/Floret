//! The bar at the top of the main window.

use floret_core::i18n::TextKey;
use floret_core::model::ViewMode;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, Anchor, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, Window, div,
};

use super::MainWindow;
use crate::actions::{
    CloseWindow, ExportMarkdown, ImportMarkdown, NewNote, OpenAbout, OpenCommandPalette,
    OpenShortcutsReference, Quit, ShortcutId, ToggleSidebar,
};
use crate::assets::Lucide;
use crate::state::AppEvent;
use crate::text::{AppText, tr, tr_app};
use crate::theme::{px_at_100, ui_rems};
use crate::views::about::HELP_URL;
use crate::views::note_actions;
use crate::views::widgets::{
    blossom_badge, title_bar, title_bar_controls, title_bar_row, toggle_look,
};

/// How wide the window has to be, at 100 % UI scale, for these buttons to say in words what
/// they do.
const ROOM_FOR_NEW_NOTE: f32 = 760.;
const ROOM_FOR_QUICK_NOTE: f32 = 900.;

impl MainWindow {
    pub(super) fn render_title_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let state = self.app.read(cx);
        let untitled = tr(cx, TextKey::Untitled);
        let active_title = state.active_note().map(|note| note.display_title(untitled));
        let has_boards = state.config().board_view;
        let width = px_at_100(window.viewport_size().width, cx.theme().font_size);
        let tool = |id: &'static str, icon: Lucide, hint: SharedString| {
            Button::new(id).icon(icon).ghost().small().tooltip(hint)
        };

        title_bar()
            // Only asked on Linux, where the button to close the window is Floret's own.
            .on_close_window(|_, window, cx| window.dispatch_action(Box::new(CloseWindow), cx))
            .child(
                title_bar_row()
                    .pr_2()
                    .gap_3()
                    .justify_between()
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_2()
                            .items_center()
                            .child(
                                title_bar_controls()
                                    .debug_selector(|| "sidebar-button".into())
                                    .child(
                                        tool(
                                            "tb-sidebar",
                                            Lucide::PanelLeft,
                                            ShortcutId::MainSidebar
                                                .hint(tr_app(cx, AppText::ToggleSidebar), cx),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.on_toggle_sidebar(&ToggleSidebar, window, cx);
                                            }),
                                        ),
                                    ),
                            )
                            .child(blossom_badge(cx))
                            .child(div().font_semibold().child(floret_core::APP_NAME))
                            .when_some(active_title, |this, title| {
                                this.child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(SharedString::from(format!("· {title}"))),
                                )
                            }),
                    )
                    .child(
                        title_bar_controls()
                            .gap_1()
                            .child(self.render_mode_group(cx))
                            .when(has_boards, |this| {
                                let hint = ShortcutId::MainBoard;
                                let hint = hint.hint(tr_app(cx, AppText::Board), cx);
                                let button = tool("tb-board", Lucide::Workflow, hint);
                                this.child(toggle_look(button, self.board.is_some()).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.show_board(window, cx);
                                    }),
                                ))
                            })
                            .child(div().w(ui_rems(6.)))
                            .child(
                                tool(
                                    "tb-new",
                                    Lucide::SquarePen,
                                    ShortcutId::NewNote.hint(tr(cx, TextKey::NewNote), cx),
                                )
                                .when(width >= ROOM_FOR_NEW_NOTE, |this| {
                                    this.label(tr(cx, TextKey::NewNote))
                                })
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(NewNote), cx);
                                }),
                            )
                            .child(
                                tool(
                                    "tb-quick",
                                    Lucide::Zap,
                                    ShortcutId::QuickNote.hint(tr(cx, TextKey::QuickNote), cx),
                                )
                                .when(width >= ROOM_FOR_QUICK_NOTE, |this| {
                                    this.label(tr(cx, TextKey::QuickNote))
                                })
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.request(AppEvent::RequestOpenQuickNote, cx);
                                    },
                                )),
                            )
                            .child(div().w(ui_rems(6.)))
                            .child(
                                toggle_look(
                                    tool(
                                        "tb-palette",
                                        Lucide::TextSearch,
                                        ShortcutId::MainCommandPalette
                                            .hint(tr_app(cx, AppText::CommandPalette), cx),
                                    ),
                                    self.palette.is_some(),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.on_open_palette(&OpenCommandPalette, window, cx);
                                    },
                                )),
                            )
                            .child(
                                tool(
                                    "tb-settings",
                                    Lucide::Settings,
                                    ShortcutId::Settings.hint(tr(cx, TextKey::Settings), cx),
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.request(AppEvent::RequestOpenSettings, cx);
                                    },
                                )),
                            )
                            .child(self.render_more_button(cx)),
                    ),
            )
    }

    fn render_mode_group(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // None of them while the board is there instead.
        let shown = self.board.is_none().then(|| self.app.read(cx).view_mode());
        let button = |id: &'static str, icon: Lucide, key: TextKey, keys: ShortcutId, mode| {
            let button = Button::new(id)
                .icon(icon)
                .tooltip(keys.hint(tr(cx, key), cx));
            toggle_look(button, shown == Some(mode))
        };
        let buttons = ViewMode::ALL.map(|mode| match mode {
            ViewMode::Edit => button(
                "mode-edit",
                Lucide::PencilLine,
                TextKey::ModeEdit,
                ShortcutId::MainEditMode,
                mode,
            ),
            ViewMode::Split => button(
                "mode-split",
                Lucide::Columns2,
                TextKey::ModeSplit,
                ShortcutId::MainSplitMode,
                mode,
            ),
            ViewMode::Preview => button(
                "mode-preview",
                Lucide::BookOpenText,
                TextKey::ModePreview,
                ShortcutId::MainPreviewMode,
                mode,
            ),
        });
        ButtonGroup::new("view-mode")
            .small()
            .compact()
            .children(buttons)
            .on_click(cx.listener(|this, clicked: &Vec<usize>, window, cx| {
                if let Some(mode) = clicked.first().and_then(|ix| ViewMode::ALL.get(*ix)) {
                    this.set_mode(*mode, window, cx);
                }
            }))
    }

    /// What is needed less often is in a menu, with names and keys.
    fn render_more_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let has_note = self.active_id(cx).is_some();
        let focus = self.focus_handle.clone();
        let menu = move |menu: PopupMenu, _: &mut Window, cx: &mut Context<PopupMenu>| {
            // What the keys do as well, wherever the focus is.
            let menu = menu.action_context(focus.clone());
            more_items(menu, has_note, cx)
        };
        div().debug_selector(|| "tb-more".into()).child(
            Button::new("tb-more")
                .icon(Lucide::Ellipsis)
                .ghost()
                .small()
                .tooltip(tr_app(cx, AppText::MoreActions))
                .dropdown_menu_with_anchor(Anchor::TopRight, menu),
        )
    }
}

fn more_items(menu: PopupMenu, has_note: bool, cx: &App) -> PopupMenu {
    let item = |label: &'static str, icon: Lucide, action: Box<dyn Action>| {
        let icon = Icon::new(icon);
        PopupMenuItem::new(label).icon(icon).action(action)
    };
    menu.item(item(
        tr(cx, TextKey::ImportMarkdown),
        Lucide::Download,
        Box::new(ImportMarkdown),
    ))
    .item(
        item(
            tr(cx, TextKey::ExportMarkdown),
            Lucide::Upload,
            Box::new(ExportMarkdown),
        )
        .disabled(!has_note),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::ExportAllNotes))
            .icon(Icon::new(Lucide::FolderDown))
            .disabled(!has_note)
            .on_click(|_, window, cx| note_actions::export_all_notes(window, cx)),
    )
    .separator()
    .item(item(
        tr_app(cx, AppText::KeyboardShortcuts),
        Lucide::Keyboard,
        Box::new(OpenShortcutsReference),
    ))
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::Help))
            .icon(Icon::new(Lucide::CircleQuestionMark))
            .on_click(|_, _, cx| cx.open_url(HELP_URL)),
    )
    .item(
        PopupMenuItem::new(tr_app(cx, AppText::CheckForUpdates))
            .icon(Icon::new(Lucide::RefreshCw))
            .on_click(|_, _, cx| crate::views::updates::check_for_updates(cx)),
    )
    .item(item(
        tr(cx, TextKey::SettingsAbout),
        Lucide::Info,
        Box::new(OpenAbout),
    ))
    .separator()
    .item(PopupMenuItem::new(tr(cx, TextKey::TrayQuit)).action(Box::new(Quit)))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, px, size};

    use crate::test_app::{TestApp, bounds, click, resize};
    use crate::views::main_window::layout::MIN_SIZE;

    #[gpui_kit::test]
    fn everything_is_in_reach_however_narrow_the_window_is(cx: &mut TestAppContext) {
        let app = TestApp::start(&["A title that goes on and on. ".repeat(20).trim()], cx);
        let window = app.open_main(cx);
        for scale in [1., 1.5, 2.] {
            app.zoom(scale, cx);
            for width in [MIN_SIZE.width * scale, 1080., 1600.] {
                resize(window, size(px(width), px(720.)), cx);
                let sidebar = bounds(window, "sidebar-button", cx).expect("drawn");
                let controls = bounds(window, "title-bar-controls", cx).expect("drawn");
                let place = format!("{width} at {scale}: {sidebar:?} {controls:?}");
                assert!(sidebar.right() <= controls.left(), "{place}");
                assert!(controls.right() <= px(width), "{place}");
            }
        }
    }

    #[gpui_kit::test]
    fn the_sidebar_comes_back_with_a_click(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = app.open_main(cx);
        for is_shown in [false, true] {
            let button = bounds(window, "sidebar-button", cx).expect("drawn");
            click(window, button.center(), cx);
            cx.run_until_parked();
            assert_eq!(bounds(window, "sidebar", cx).is_some(), is_shown);
        }
    }
}
