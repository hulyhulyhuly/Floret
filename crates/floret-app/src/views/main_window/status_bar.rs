//! The bar at the bottom of the main window.

use std::time::Duration;

use floret_core::i18n::TextKey;
use floret_core::model::NoteId;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div,
};

use super::MainWindow;
use crate::actions::SaveNote;
use crate::assets::Lucide;
use crate::state::Toast;
use crate::text::{AppText, tr, tr_app, tr_fmt};
use crate::theme::ui_rems;
use crate::views::editor::SaveStatus;
use crate::views::note_actions;
use crate::views::note_links::{LinkPlace, linked_note_items};

/// How long a toast stays in the status bar.
const TOAST_DURATION: Duration = Duration::from_millis(3500);
/// One with a button has to be read, and the pointer has to get there.
const OFFER_DURATION: Duration = Duration::from_secs(10);

impl MainWindow {
    pub(super) fn show_toast(&mut self, toast: Toast, cx: &mut Context<Self>) {
        let duration = if toast.action.is_some() {
            OFFER_DURATION
        } else {
            TOAST_DURATION
        };
        self.toast = Some(toast);
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let state = self.app.read(cx);
        let has_note = state.active_note_id().is_some();
        let links = state
            .active_note_id()
            .map(|id| (id, state.linked_with(id).len()))
            .filter(|(_, count)| *count > 0 || state.config().tile_links);
        let mode = state.view_mode();
        let status = match self.editor.read(cx).status() {
            SaveStatus::Saved if self.title.is_edited(cx) => SaveStatus::Unsaved,
            status => status.clone(),
        };
        let (status_text, status_color): (SharedString, _) = match &status {
            SaveStatus::Saved => (tr(cx, TextKey::Saved).into(), theme.muted_foreground),
            SaveStatus::Unsaved => (tr(cx, TextKey::Unsaved).into(), theme.warning),
            SaveStatus::Failed(message) => (message.clone(), theme.danger),
        };

        h_flex()
            .flex_none()
            .h(ui_rems(28.))
            .px_3()
            .gap_3()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .text_xs()
            .text_color(theme.muted_foreground)
            .when_some(links, |this, (id, count)| {
                this.child(linked_notes_button(id, count, cx))
            })
            // What changes its width while one is typing comes last, so that nothing else
            // is moved by it.
            .when(has_note, |this| {
                this.child(tr_fmt(
                    cx,
                    TextKey::WordCountValue,
                    &[("count", &self.words.count)],
                ))
                .child(div().text_color(status_color).child(status_text))
                .when(status != SaveStatus::Saved, |this| {
                    this.child(
                        Button::new("status-save")
                            .icon(Lucide::Save)
                            .label(tr_app(cx, AppText::Save))
                            .ghost()
                            .xsmall()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_save(&SaveNote, window, cx);
                            })),
                    )
                })
            })
            .child(div().flex_1())
            .when_some(self.toast.as_ref(), |this, toast| {
                let color = if toast.is_error {
                    theme.danger
                } else {
                    theme.success
                };
                this.child(
                    h_flex()
                        .id("toast")
                        .min_w_0()
                        .gap_1()
                        .items_center()
                        .px_2()
                        .rounded(theme.radius)
                        .bg(color.opacity(0.12))
                        .text_color(color)
                        .child(
                            Icon::new(if toast.is_error {
                                IconName::TriangleAlert
                            } else {
                                IconName::CircleCheck
                            })
                            .xsmall(),
                        )
                        .child(div().truncate().child(toast.message.clone()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toast = None;
                            cx.notify();
                        })),
                )
                .when_some(toast.action, |this, action| {
                    let button = Button::new("toast-action")
                        .label(tr_app(cx, action.label()))
                        .outline()
                        .xsmall()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toast = None;
                            this.app.update(cx, |state, cx| state.act(action, cx));
                            cx.notify();
                        }));
                    this.child(
                        div()
                            .debug_selector(|| "toast-action".into())
                            .flex_none()
                            .child(button),
                    )
                })
            })
            .children(crate::views::updates::status_bar_hint(cx))
            .child(match self.board_counts(cx) {
                Some(counts) => SharedString::from(counts),
                None => tr(cx, TextKey::from(mode)).into(),
            })
    }
}

/// How many notes `id` is linked with, and a menu that leads to them.
fn linked_notes_button(id: NoteId, count: usize, cx: &App) -> impl IntoElement + use<> {
    let button = Button::new("status-links")
        .icon(Lucide::Link)
        .label(count.to_string())
        .ghost()
        .xsmall()
        .tooltip(tr_app(cx, AppText::LinkedNotes))
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, cx| {
            let menu = linked_note_items(menu, id, LinkPlace::MainWindow, cx);
            let link = PopupMenuItem::new(tr_app(cx, AppText::LinkToNote))
                .icon(Icon::new(Lucide::Link))
                .on_click(move |_, _, cx| note_actions::request_link_picker(id, cx));
            menu.when(count > 0, PopupMenu::separator).item(link)
        });
    div()
        .debug_selector(|| "status-links".into())
        .flex_none()
        .child(button)
}
