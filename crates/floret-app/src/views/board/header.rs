//! The bar above the board: which board it is, what can be put on it, and the zoom.

use floret_core::boards::BoardId;
use floret_core::i18n::TextKey;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex,
};
use gpui_kit::{
    App, Context, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, Window, div, px,
};

use super::menus::act;
use super::{BoardEvent, BoardView, ZOOM_STEP};
use crate::actions::ShortcutId;
use crate::assets::Lucide;
use crate::open_board::HistoryStep;
use crate::state::FloretAppGlobal;
use crate::text::{AppText, tr, tr_app, tr_app_fmt};
use crate::theme::ui_rems;
use crate::views::note_actions::{TextPrompt, prompt_for_text};
use crate::views::note_links::shortened;

impl BoardView {
    pub(super) fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.app.read(cx);
        let (can_undo, can_redo) = (
            state.can_step_board(HistoryStep::Undo),
            state.can_step_board(HistoryStep::Redo),
        );
        let is_empty = self.scene.cards.is_empty();
        let theme = cx.theme();
        let tool = |id: &'static str, icon: Lucide, hint: SharedString| {
            Button::new(id).icon(icon).ghost().small().tooltip(hint)
        };
        let zoom = format!("{}%", (self.camera.zoom * 100.).round());

        h_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .px_2()
            .py_1()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .child(self.render_name(cx))
            .child(div().flex_1())
            .child(
                tool(
                    "board-add",
                    Lucide::ListPlus,
                    ShortcutId::BoardAdd.hint(tr_app(cx, AppText::AddNotesToBoard), cx),
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(BoardEvent::ChooseNotes))),
            )
            .child(
                tool(
                    "board-frame",
                    Lucide::SquareDashed,
                    ShortcutId::BoardFrame.hint(tr_app(cx, AppText::NewFrame), cx),
                )
                .on_click(cx.listener(|this, _, window, cx| this.frame_selection(window, cx))),
            )
            .child(
                tool(
                    "board-tidy",
                    Lucide::Network,
                    tr_app(cx, AppText::TidyUpBoard).into(),
                )
                .disabled(is_empty)
                .on_click(cx.listener(|this, _, _, cx| this.tidy_up(cx))),
            )
            .child(separator(cx))
            .child(
                tool(
                    "board-undo",
                    Lucide::Undo2,
                    ShortcutId::BoardUndo.hint(tr_app(cx, AppText::UndoBoard), cx),
                )
                .disabled(!can_undo)
                .on_click(cx.listener(|this, _, _, cx| this.step(HistoryStep::Undo, cx))),
            )
            .child(
                tool(
                    "board-redo",
                    Lucide::Redo2,
                    ShortcutId::BoardRedo.hint(tr_app(cx, AppText::RedoBoard), cx),
                )
                .disabled(!can_redo)
                .on_click(cx.listener(|this, _, _, cx| this.step(HistoryStep::Redo, cx))),
            )
            .child(separator(cx))
            .child(
                tool(
                    "board-shrink",
                    Lucide::Minus,
                    ShortcutId::BoardShrink.hint(tr_app(cx, AppText::BoardZoomOut), cx),
                )
                .on_click(cx.listener(|this, _, _, cx| this.zoom_by(1. / ZOOM_STEP, cx))),
            )
            .child(
                // As wide as it can get, or the buttons would move under the pointer.
                div().w(ui_rems(60.)).child(
                    Button::new("board-zoom")
                        .label(zoom)
                        .ghost()
                        .small()
                        .w_full()
                        .tooltip(
                            ShortcutId::BoardNaturalSize
                                .hint(tr_app(cx, AppText::BoardNaturalSize), cx),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.zoom_in_place(1., cx);
                        })),
                ),
            )
            .child(
                tool(
                    "board-magnify",
                    Lucide::Plus,
                    ShortcutId::BoardMagnify.hint(tr_app(cx, AppText::BoardZoomIn), cx),
                )
                .on_click(cx.listener(|this, _, _, cx| this.zoom_by(ZOOM_STEP, cx))),
            )
            .child(
                div().debug_selector(|| "board-fit".into()).child(
                    tool(
                        "board-fit",
                        Lucide::Maximize,
                        ShortcutId::BoardFit.hint(tr_app(cx, AppText::ZoomToFit), cx),
                    )
                    .disabled(is_empty)
                    .on_click(cx.listener(|this, _, _, cx| this.fit(cx))),
                ),
            )
    }

    /// The name of the board, and the menu with the other ones.
    fn render_name(&self, cx: &mut Context<Self>) -> Div {
        let name = self
            .app
            .read(cx)
            .board()
            .map(|board| board.name().to_owned());
        let view = cx.entity().downgrade();
        div()
            .debug_selector(|| "board-name".into())
            .min_w(ui_rems(40.))
            .child(
                Button::new("board-name")
                    .icon(Lucide::ChevronDown)
                    .label(SharedString::from(name.unwrap_or_default()))
                    .ghost()
                    .small()
                    .max_w_full()
                    .dropdown_menu(move |menu, _, cx| match view.upgrade() {
                        Some(view) => boards_menu(menu, &view, cx),
                        None => menu,
                    }),
            )
    }

    // ----- Boards as a whole ---------------------------------------------------

    fn open_other(&mut self, id: BoardId, cx: &mut Context<Self>) {
        self.save(cx);
        self.app
            .update(cx, |state, cx| state.open_board(Some(id), cx));
    }

    pub(super) fn prompt_new_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
        let prompt = TextPrompt {
            title: tr_app(cx, AppText::NewBoard).trim_end_matches('…'),
            placeholder: tr_app(cx, AppText::BoardName),
            ok: tr(cx, TextKey::Create),
            initial: String::new(),
            may_be_blank: false,
        };
        prompt_for_text(prompt, window, cx, |name, cx| {
            let state = FloretAppGlobal::state(cx);
            state.update(cx, |state, cx| state.create_board(name, cx))
        });
    }

    pub(super) fn prompt_board_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = self.app.read(cx).board() else {
            return;
        };
        let prompt = TextPrompt {
            title: tr_app(cx, AppText::RenameBoard).trim_end_matches('…'),
            placeholder: tr_app(cx, AppText::BoardName),
            ok: tr(cx, TextKey::Rename),
            initial: board.name().to_owned(),
            may_be_blank: false,
        };
        let view = cx.entity().downgrade();
        prompt_for_text(prompt, window, cx, move |name, cx| {
            let renamed = view.update(cx, |this, cx| this.change(|board| board.rename(name), cx));
            // With the view gone, there is no board to rename any more.
            renamed.map_or(true, |renamed| renamed.is_some())
        });
    }

    pub(super) fn confirm_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self
            .app
            .read(cx)
            .board()
            .map(|board| board.name().to_owned())
        else {
            return;
        };
        window.open_alert_dialog(cx, move |alert, _, cx| {
            alert
                .title(tr_app(cx, AppText::DeleteBoard).trim_end_matches('…'))
                .description(tr_app_fmt(
                    cx,
                    AppText::DeleteBoardConfirm,
                    &[("name", &name)],
                ))
                .confirm()
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(tr(cx, TextKey::Delete))
                        .ok_variant(ButtonVariant::Danger)
                        .cancel_text(tr(cx, TextKey::Cancel)),
                )
                .on_ok(|_, _, cx| {
                    let state = FloretAppGlobal::state(cx);
                    state.update(cx, |state, cx| state.delete_board(cx));
                    true
                })
        });
    }

    /// Writes the board into a folder that the user picks, for other programs.
    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
        let dialog = rfd::AsyncFileDialog::new().set_parent(window);
        let app = self.app.clone();
        cx.spawn(async move |_, cx| {
            let Some(folder) = dialog.pick_folder().await else {
                return;
            };
            let folder = folder.path().to_path_buf();
            app.update(cx, |state, cx| state.request_flush(cx));
            // The editors save what was typed first.
            cx.update(|cx| {
                cx.defer(move |cx| {
                    app.update(cx, |state, cx| state.export_board(&folder, cx));
                });
            });
        })
        .detach();
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .add_filter(tr_app(cx, AppText::CanvasFiles), &["canvas"]);
        let app = self.app.clone();
        cx.spawn(async move |_, cx| {
            if let Some(file) = dialog.pick_file().await {
                let path = file.path().to_path_buf();
                app.update(cx, |state, cx| state.import_canvas(&path, cx));
            }
        })
        .detach();
    }
}

fn boards_menu(menu: PopupMenu, view: &Entity<BoardView>, cx: &mut App) -> PopupMenu {
    let app = view.read(cx).app.clone();
    let open = app.read(cx).board().map(|board| board.id);
    let boards = app.update(cx, |state, cx| state.boards(cx));
    let menu = boards.into_iter().fold(menu, |menu, board| {
        let id = board.id;
        let view = view.downgrade();
        menu.item(
            PopupMenuItem::new(shortened(board.name()))
                .checked(Some(id) == open)
                .on_click(move |_, _, cx| {
                    view.update(cx, |this, cx| this.open_other(id, cx)).ok();
                }),
        )
    });
    let item = |text: AppText,
                icon: Lucide,
                does: fn(&mut BoardView, &mut Window, &mut Context<BoardView>)| {
        PopupMenuItem::new(tr_app(cx, text))
            .icon(Icon::new(icon))
            .on_click(act(view, does))
    };
    menu.separator()
        .item(item(
            AppText::NewBoard,
            Lucide::Plus,
            BoardView::prompt_new_board,
        ))
        .item(item(
            AppText::RenameBoard,
            Lucide::Pencil,
            BoardView::prompt_board_name,
        ))
        .item(item(
            AppText::ExportBoard,
            Lucide::Upload,
            BoardView::export,
        ))
        .item(item(
            AppText::ImportBoard,
            Lucide::Download,
            BoardView::import,
        ))
        .separator()
        .item(
            item(
                AppText::DeleteBoard,
                Lucide::Trash,
                BoardView::confirm_delete,
            )
            .danger(),
        )
}

fn separator(cx: &App) -> Div {
    div()
        .flex_none()
        .w(px(1.))
        .h(ui_rems(16.))
        .mx_1()
        .bg(cx.theme().border)
}
