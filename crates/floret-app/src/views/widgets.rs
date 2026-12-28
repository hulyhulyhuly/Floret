//! Small building blocks shared by several windows.

use floret_core::markdown::TaskProgress;
use floret_core::model::NoteColor;
use floret_core::storage::IMAGE_EXTENSIONS;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Selectable as _, Sizable as _, TitleBar, WindowExt as _, h_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, InteractiveElement as _, IntoElement, Keystroke, ParentElement as _, Rems,
    SharedString, Styled as _, Window, div, img, px,
};
use jiff::civil::Date;
use jiff::{Timestamp, ZonedDateTime};

use crate::assets::Lucide;
use crate::state::{FloretAppGlobal, Toast, ToastKind};
use crate::text::{AppText, tr_app, tr_app_fmt};
use crate::theme::{NotePalette, brand_mark_path, note_palette_for, ui_rems};
use crate::views::TITLE_BAR_HEIGHT_AT_100;

/// gpui-component's `TitleBar`, its height following the UI scale like the
/// text in it. Every Floret window uses this rather than `TitleBar::new()`.
pub(crate) fn title_bar() -> TitleBar {
    TitleBar::new().h(ui_rems(TITLE_BAR_HEIGHT_AT_100))
}

/// The content of a `TitleBar`: as wide as the bar leaves room for.
///
/// The bar never gets narrower than its content asks to be, and a title asks
/// for its full width even if it may be cut off. A long one would push the
/// controls (in the main window even minimize, maximize and close) out of the
/// window. This row asks for no width of its own, so whatever may shrink in it
/// does.
pub(crate) fn title_bar_row() -> Div {
    h_flex().w_0().flex_1().min_w_0().items_center()
}

/// One key of a shortcut, drawn as a small key cap.
pub(crate) fn key_cap(label: impl Into<SharedString>, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_none()
        .px_1p5()
        .rounded(ui_rems(4.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .text_xs()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .child(label.into())
}

/// The key caps of one keystroke in the host OS's notation, see [`crate::keycaps`].
pub(crate) fn keystroke_caps(keystroke: &Keystroke, cx: &App) -> Div {
    let os = crate::keycaps::host_os(cx);
    h_flex().gap_0p5().children(
        crate::keycaps::key_caps(keystroke, os)
            .into_iter()
            .map(|cap| key_cap(cap, cx)),
    )
}

/// A round swatch of a note color. `diameter` is usually a [`ui_rems`]
/// length, so the dot grows with the UI scale.
pub(crate) fn color_dot(color: NoteColor, diameter: Rems, cx: &App) -> Div {
    let palette = note_palette_for(color, cx);
    div()
        .flex_none()
        .size(diameter)
        .rounded_full()
        .bg(palette.dot)
        .border_1()
        .border_color(palette.border)
}

/// A row for clickable controls inside a `TitleBar`.
///
/// The bar is a window drag region. On Windows the OS asks GPUI which area
/// is under the pointer and starts a native move for the drag region, so a
/// control's press would never reach it; on macOS and Linux the bar starts
/// the move itself. Occluding the row keeps the drag region out of the hit
/// test (and the bar's handlers quiet) wherever a control sits, while the
/// rest of the bar still drags the window.
pub(crate) fn title_bar_controls() -> Div {
    h_flex()
        .flex_none()
        .items_center()
        .occlude()
        .debug_selector(|| "title-bar-controls".into())
}

/// The look of a button for something that is on or off. A selected ghost button can hardly
/// be told from the others.
pub(crate) fn toggle_look(button: Button, is_on: bool) -> Button {
    if is_on {
        button.primary().selected(true)
    } else {
        button.ghost()
    }
}

/// A thin line between groups of [`title_bar_controls`] on note paper.
pub(crate) fn title_bar_separator(palette: &NotePalette) -> Div {
    div()
        .flex_none()
        .w(px(1.))
        .h(ui_rems(14.))
        .mx_0p5()
        .bg(palette.border)
}

/// Shows an app toast in `window` (the main window has its own status-bar
/// toasts; other windows use the component notification layer).
pub(crate) fn show_window_toast(toast: Toast, window: &mut Window, cx: &mut App) {
    let notification = match toast.kind {
        ToastKind::Done => Notification::success(toast.message),
        ToastKind::Hint => Notification::info(toast.message),
        ToastKind::Error => Notification::error(toast.message),
    };
    let layer = &cx.theme().notification;
    let room = window.viewport_size().width - layer.margins.left - layer.margins.right;
    let is_narrow = room < layer.width;
    let notification = notification
        .when_some(toast.action, |notification, action| {
            let button = move |cx: &mut Context<Notification>| {
                let on_click = cx.listener(move |notification, _, window, cx| {
                    notification.dismiss(window, cx);
                    let state = FloretAppGlobal::state(cx);
                    state.update(cx, |state, cx| state.act(action, cx));
                });
                Button::new("toast-action")
                    .label(tr_app(cx, action.label()))
                    .on_click(on_click)
            };
            let notification = if is_narrow {
                // Below the message, which needs all of the width.
                notification.content(move |_, _, cx| {
                    h_flex()
                        .debug_selector(|| "toast-action".into())
                        .pt_2()
                        .child(button(cx).small())
                        .into_any_element()
                })
            } else {
                notification.action(move |_, _, cx| button(cx))
            };
            // One with a button would stay until somebody closes it.
            notification.autohide(true)
        })
        // Most tiles are narrower than the layer, which ends at the right edge.
        .when(is_narrow, |notification| notification.w(room).ml_auto());
    window.push_notification(notification, cx);
}

/// Floret's Lily of the Valley mark, used in title bars; follows the active theme.
pub(crate) fn blossom_badge(cx: &App) -> impl IntoElement {
    img(brand_mark_path(cx.theme().is_dark()))
        .flex_none()
        .size(ui_rems(20.))
}

/// A compact, scaled pill showing GFM task completion (e.g. `3/5`).
///
/// Uses a quiet tint while tasks remain and an accented check pill once every
/// task is done (`progress.is_complete()`). `on_note_paper` adapts colors for
/// a tinted tile header versus the main window's neutral sidebar.
pub(crate) fn task_progress_badge(
    progress: TaskProgress,
    palette: &NotePalette,
    on_note_paper: bool,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let complete = progress.is_complete();
    let (bg, fg, border) = match (on_note_paper, complete) {
        (true, true) => (
            palette.accent.opacity(0.18),
            palette.accent,
            palette.accent.opacity(0.45),
        ),
        (true, false) => (
            palette.surface_bg.opacity(0.7),
            palette.foreground.opacity(0.8),
            palette.border,
        ),
        (false, true) => (
            theme.success.opacity(0.14),
            theme.success,
            theme.success.opacity(0.35),
        ),
        (false, false) => (theme.secondary, theme.muted_foreground, theme.border),
    };
    let icon = if complete {
        Lucide::Check
    } else {
        Lucide::ListTodo
    };

    h_flex()
        .flex_none()
        .items_center()
        .gap(ui_rems(3.))
        .px(ui_rems(5.))
        .py(ui_rems(1.))
        .rounded_full()
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .child(Icon::new(icon).size(ui_rems(11.)))
        .child(SharedString::from(format!(
            "{}/{}",
            progress.done, progress.total
        )))
}

/// Says on top of a tile what letting go of something does there.
pub(crate) fn action_pill(icon: Lucide, text: AppText, palette: &NotePalette, cx: &App) -> Div {
    h_flex()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(palette.accent)
        .text_color(palette.surface_bg)
        .text_sm()
        .child(Icon::new(icon).small())
        .child(tr_app(cx, text))
}

/// "Just now", "5 min ago", "Yesterday" or a local date.
pub(crate) fn relative_time(time: Timestamp, cx: &App) -> String {
    match Age::of(time, &ZonedDateTime::now()) {
        Age::JustNow => tr_app(cx, AppText::JustNow).to_owned(),
        Age::Minutes(count) => tr_app_fmt(cx, AppText::MinutesAgo, &[("count", &count)]),
        Age::Hours(count) => tr_app_fmt(cx, AppText::HoursAgo, &[("count", &count)]),
        Age::Yesterday => tr_app(cx, AppText::Yesterday).to_owned(),
        Age::Days(date) => date.to_string(),
    }
}

/// How long ago something was, as precisely as people say it.
#[derive(Debug, PartialEq, Eq)]
enum Age {
    /// Or in the future, if the clock was set back.
    JustNow,
    Minutes(i64),
    /// Fewer than 24, no matter whether a midnight was among them.
    Hours(i64),
    Yesterday,
    /// It was on this day.
    Days(Date),
}

impl Age {
    /// Days begin where the time zone of `now` says.
    fn of(time: Timestamp, now: &ZonedDateTime) -> Self {
        let elapsed = now.timestamp().duration_since(time);
        match (elapsed.as_mins(), elapsed.as_hours()) {
            (..1, _) => Self::JustNow,
            (minutes @ ..60, _) => Self::Minutes(minutes),
            (_, hours @ ..24) => Self::Hours(hours),
            _ => {
                let day = time.to_zoned_datetime(now.time_zone().clone()).date();
                match now.date().yesterday() {
                    Ok(yesterday) if yesterday == day => Self::Yesterday,
                    _ => Self::Days(day),
                }
            }
        }
    }
}

/// A muted, centered message for empty states.
pub(crate) fn empty_state(message: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(message.into())
}

/// Markdown/text file filters for import dialogs.
const MARKDOWN_EXTENSIONS: [&str; 2] = ["md", "markdown"];
const TEXT_EXTENSIONS: [&str; 1] = ["txt"];

/// An "open Markdown file" dialog, modal to `window`.
pub(crate) fn markdown_open_dialog(window: &Window, cx: &App) -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new()
        .set_parent(window)
        .add_filter(tr_app(cx, AppText::MarkdownFiles), &MARKDOWN_EXTENSIONS)
        .add_filter(tr_app(cx, AppText::TextFiles), &TEXT_EXTENSIONS)
}

/// A "save as Markdown" dialog suggesting `file_name`.
pub(crate) fn markdown_save_dialog(
    file_name: &str,
    window: &Window,
    cx: &App,
) -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new()
        .set_parent(window)
        .set_file_name(file_name)
        .add_filter(tr_app(cx, AppText::MarkdownFiles), &MARKDOWN_EXTENSIONS)
        .add_filter(tr_app(cx, AppText::TextFiles), &TEXT_EXTENSIONS)
}

/// A dialog to choose a folder in, to write something there.
pub(crate) fn folder_dialog(window: &Window) -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new().set_parent(window)
}

/// An "open image" dialog limited to the formats the store accepts.
pub(crate) fn image_open_dialog(window: &Window, cx: &App) -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new()
        .set_parent(window)
        .add_filter(tr_app(cx, AppText::ImageFiles), &IMAGE_EXTENSIONS)
}

/// An excerpt without the leading text a row already shows as its title
/// (a derived title is the note's first line, so the excerpt would otherwise
/// repeat it). Only strips at a word boundary.
pub(crate) fn row_excerpt(excerpt: &str, title: &str) -> String {
    match excerpt.strip_prefix(title) {
        Some(rest) if !title.is_empty() && (rest.is_empty() || rest.starts_with(' ')) => {
            rest.trim_start().to_owned()
        }
        _ => excerpt.to_owned(),
    }
}

/// A file name for exporting a note titled `title`: path separators and
/// characters Windows forbids are replaced, and `.md` is appended.
pub(crate) fn export_file_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    let stem = if trimmed.is_empty() { "note" } else { trimmed };
    format!("{stem}.md")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{TestAppContext, size};
    use jiff::civil::date;

    use super::*;
    use crate::state::ToastAction;
    use crate::test_app::{TestApp, bounds, resize};

    #[gpui_kit::test]
    fn a_message_fits_into_a_narrow_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = app.open_tile(app.notes[0], cx);
        for width in [200., 320.] {
            resize(window, size(px(width), px(400.)), cx);
            let toast = Toast {
                message: "A message that needs more than one line there".into(),
                kind: ToastKind::Done,
                action: Some(ToastAction::UndoDelete),
            };
            window
                .update(cx, |_, window, cx| show_window_toast(toast, window, cx))
                .expect("the window");
            app.wait(Duration::from_secs(1), cx);
            // As wide as the message above it.
            let place = bounds(window, "toast-action", cx).expect("drawn");
            assert!(place.left() > px(0.), "{width}: {place:?}");
            assert!(place.right() < px(width), "{width}: {place:?}");
            assert!(place.size.width > px(width / 2.), "{width}: {place:?}");
            app.wait(Duration::from_mins(1), cx);
        }
    }

    #[test]
    fn ages_are_told_as_people_tell_them() {
        let now: ZonedDateTime = "2026-03-04T08:00:00+08:00[+08:00]".parse().expect("now");
        let age = |time: &str| Age::of(time.parse().expect("time"), &now);
        assert_eq!(
            age("2026-03-04T08:05:00+08:00"),
            Age::JustNow,
            "clock set back"
        );
        assert_eq!(age("2026-03-04T07:59:01+08:00"), Age::JustNow);
        assert_eq!(age("2026-03-04T07:59:00+08:00"), Age::Minutes(1));
        assert_eq!(age("2026-03-04T07:00:01+08:00"), Age::Minutes(59));
        assert_eq!(age("2026-03-04T07:00:00+08:00"), Age::Hours(1));
        assert_eq!(age("2026-03-03T08:00:01+08:00"), Age::Hours(23));
        assert_eq!(age("2026-03-03T08:00:00+08:00"), Age::Yesterday);
        assert_eq!(age("2026-03-03T00:00:00+08:00"), Age::Yesterday);
        // Only 33 hours ago, but not yesterday. In UTC, it would be.
        assert_eq!(
            age("2026-03-02T23:00:00+08:00"),
            Age::Days(date(2026, 3, 2))
        );
    }

    #[test]
    fn export_file_names_are_safe() {
        assert_eq!(export_file_name("Groceries"), "Groceries.md");
        assert_eq!(export_file_name("a/b: c?"), "a-b- c-.md");
        assert_eq!(export_file_name("  ..  "), "note.md");
        assert_eq!(export_file_name("日記"), "日記.md");
    }

    #[test]
    fn row_excerpt_drops_a_repeated_title_at_a_word_boundary() {
        assert_eq!(
            row_excerpt("Welcome to Floret Floret keeps notes", "Welcome to Floret"),
            "Floret keeps notes"
        );
        assert_eq!(row_excerpt("Groceries", "Groceries"), "");
        // Not a word boundary: "Plan" must not eat the start of "Planning".
        assert_eq!(row_excerpt("Planning ahead", "Plan"), "Planning ahead");
        assert_eq!(row_excerpt("Body text", "Other title"), "Body text");
        assert_eq!(row_excerpt("Body text", ""), "Body text");
    }
}
