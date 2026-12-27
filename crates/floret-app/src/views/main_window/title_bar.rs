//! The bar at the top of the main window.

use floret_core::i18n::TextKey;
use floret_core::model::ViewMode;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, StyledExt as _, h_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, IntoElement, ParentElement as _, SharedString, Styled as _, div};

use super::MainWindow;
use crate::actions::{
    ExportMarkdown, ImportMarkdown, NewNote, OpenAsTile, OpenCommandPalette, ShortcutId,
};
use crate::assets::Lucide;
use crate::state::AppEvent;
use crate::text::{AppText, tr, tr_app};
use crate::theme::ui_rems;
use crate::views::widgets::{blossom_badge, title_bar, title_bar_controls, title_bar_row};

impl MainWindow {
    pub(super) fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.app.read(cx);
        let untitled = tr(cx, TextKey::Untitled);
        let active_title = state.active_note().map(|note| note.display_title(untitled));
        let has_note = active_title.is_some();
        // None of them while the board is there instead.
        let mode = self.board.is_none().then(|| state.view_mode());
        let has_boards = state.config().board_view;
        let tile_open = state
            .active_note_id()
            .is_some_and(|id| state.windows.tile_windows.contains_key(&id));
        let palette_open = self.palette.is_some();

        let mode_group = ButtonGroup::new("view-mode")
            .small()
            .compact()
            .child(
                Button::new("mode-edit")
                    .icon(Lucide::PencilLine)
                    .tooltip(ShortcutId::MainEditMode.hint(tr(cx, TextKey::ModeEdit), cx))
                    .selected(mode == Some(ViewMode::Edit)),
            )
            .child(
                Button::new("mode-split")
                    .icon(Lucide::Columns2)
                    .tooltip(ShortcutId::MainSplitMode.hint(tr(cx, TextKey::ModeSplit), cx))
                    .selected(mode == Some(ViewMode::Split)),
            )
            .child(
                Button::new("mode-preview")
                    .icon(Lucide::BookOpenText)
                    .tooltip(ShortcutId::MainPreviewMode.hint(tr(cx, TextKey::ModePreview), cx))
                    .selected(mode == Some(ViewMode::Preview)),
            )
            .on_click(cx.listener(|this, clicked: &Vec<usize>, window, cx| {
                if let Some(mode) = clicked.first().and_then(|ix| ViewMode::ALL.get(*ix)) {
                    this.set_mode(*mode, window, cx);
                }
            }));

        let tool = |id: &'static str, icon: Lucide, tooltip: SharedString| {
            Button::new(id).icon(icon).ghost().small().tooltip(tooltip)
        };
        let tile_label = tr(
            cx,
            if tile_open {
                TextKey::CloseTile
            } else {
                TextKey::PinAsTile
            },
        );

        title_bar().child(
            title_bar_row()
                .pr_2()
                .gap_3()
                .justify_between()
                .child(
                    h_flex()
                        .min_w_0()
                        .gap_2()
                        .items_center()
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
                        .child(mode_group)
                        .when(has_boards, |this| {
                            this.child(
                                tool(
                                    "tb-board",
                                    Lucide::Workflow,
                                    ShortcutId::MainBoard.hint(tr_app(cx, AppText::Board), cx),
                                )
                                .selected(self.board.is_some())
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.show_board(window, cx);
                                    },
                                )),
                            )
                        })
                        .child(div().w(ui_rems(6.)))
                        .child(
                            tool(
                                "tb-palette",
                                Lucide::Command,
                                ShortcutId::MainCommandPalette
                                    .hint(tr_app(cx, AppText::CommandPalette), cx),
                            )
                            .selected(palette_open)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.on_open_palette(&OpenCommandPalette, window, cx);
                                },
                            )),
                        )
                        .child(
                            tool(
                                "tb-new",
                                Lucide::SquarePen,
                                ShortcutId::NewNote.hint(tr(cx, TextKey::NewNote), cx),
                            )
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(NewNote), cx);
                            }),
                        )
                        .child(
                            tool(
                                "tb-quick",
                                Lucide::NotebookPen,
                                ShortcutId::QuickNote.hint(tr(cx, TextKey::QuickNote), cx),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request(AppEvent::RequestOpenQuickNote, cx);
                            })),
                        )
                        .child(
                            tool(
                                "tb-tile",
                                Lucide::StickyNote,
                                ShortcutId::MainTile.hint(tile_label, cx),
                            )
                            .selected(tile_open)
                            .disabled(!has_note)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.on_open_as_tile(&OpenAsTile, window, cx);
                                },
                            )),
                        )
                        .child(
                            tool(
                                "tb-import",
                                Lucide::Download,
                                ShortcutId::MainImport.hint(tr(cx, TextKey::ImportMarkdown), cx),
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.on_import(&ImportMarkdown, window, cx);
                                },
                            )),
                        )
                        .child(
                            tool(
                                "tb-export",
                                Lucide::Upload,
                                ShortcutId::MainExport.hint(tr(cx, TextKey::ExportMarkdown), cx),
                            )
                            .disabled(!has_note)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.on_export(&ExportMarkdown, window, cx);
                                },
                            )),
                        )
                        .child(
                            tool(
                                "tb-settings",
                                Lucide::Settings,
                                ShortcutId::Settings.hint(tr(cx, TextKey::Settings), cx),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request(AppEvent::RequestOpenSettings, cx);
                            })),
                        )
                        .child(
                            tool(
                                "tb-about",
                                Lucide::Info,
                                ShortcutId::About.hint(tr(cx, TextKey::SettingsAbout), cx),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request(AppEvent::RequestOpenAbout, cx);
                            })),
                        ),
                ),
        )
    }
}
