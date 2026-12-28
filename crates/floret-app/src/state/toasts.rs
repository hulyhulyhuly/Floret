//! Messages that go away by themselves, and what they offer to do.

use gpui_kit::{Context, SharedString};

use super::{AppEvent, AppState};
use crate::text::AppText;

/// A transient message for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub message: SharedString,
    pub kind: ToastKind,
    pub action: Option<ToastAction>,
}

/// What a message is about, which its icon and its color show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    /// Something is done.
    Done,
    /// Nothing has happened, and this is why.
    Hint,
    Error,
}

/// What the button in a message does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastAction {
    /// Brings back the notes that were deleted last.
    UndoDelete,
    /// Brings back the tasks of a note as they were before all of them were changed.
    UndoTasks,
    /// Has Floret start with the computer from now on.
    LaunchAtLogin,
}

impl ToastAction {
    pub const fn label(self) -> AppText {
        match self {
            Self::UndoDelete | Self::UndoTasks => AppText::Undo,
            Self::LaunchAtLogin => AppText::TurnOnAutostart,
        }
    }
}

impl AppState {
    pub fn toast(
        &mut self,
        message: impl Into<SharedString>,
        is_error: bool,
        cx: &mut Context<Self>,
    ) {
        let message = message.into();
        let kind = if is_error {
            tracing::warn!(%message, "error toast");
            ToastKind::Error
        } else {
            ToastKind::Done
        };
        cx.emit(AppEvent::Toast(Toast {
            message,
            kind,
            action: None,
        }));
    }

    /// Tells why nothing has happened, which is neither a success nor an error.
    pub fn hint(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        cx.emit(AppEvent::Toast(Toast {
            message: message.into(),
            kind: ToastKind::Hint,
            action: None,
        }));
    }

    /// A message with a button; [`Self::act`] is what that leads to.
    pub(super) fn toast_with_action(
        message: impl Into<SharedString>,
        action: ToastAction,
        cx: &mut Context<Self>,
    ) {
        cx.emit(AppEvent::Toast(Toast {
            message: message.into(),
            kind: ToastKind::Done,
            action: Some(action),
        }));
    }

    /// Does what a message has offered.
    pub fn act(&mut self, action: ToastAction, cx: &mut Context<Self>) {
        match action {
            ToastAction::UndoDelete => self.undo_delete(cx),
            ToastAction::UndoTasks => self.undo_tasks(cx),
            ToastAction::LaunchAtLogin => {
                if self.change_config(|config| config.launch_at_login = true, cx) {
                    self.toast(self.text(AppText::AutostartIsOn), false, cx);
                }
            }
        }
    }
}
