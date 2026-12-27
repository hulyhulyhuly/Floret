//! Questions that are asked before something is done, with yes or no for an answer.

use std::cell::Cell;
use std::rc::Rc;

use floret_core::i18n::TextKey;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::{App, InteractiveElement as _, ParentElement as _, SharedString, Window, div};

use crate::text::tr;

pub(crate) struct Question {
    pub title: SharedString,
    pub description: SharedString,
    /// What the button is called that goes ahead, and how it looks.
    pub yes: &'static str,
    pub yes_variant: ButtonVariant,
}

impl Question {
    /// Asks, and calls `go_ahead` if the answer is yes.
    ///
    /// The button for that has the focus, so Enter is a yes and Escape a no. Left to itself,
    /// gpui-component would focus Cancel, and not show it before Tab is pressed: with
    /// Enter the question would go away, and nothing would tell why the note is still there.
    pub fn ask(self, window: &mut Window, cx: &mut App, go_ahead: impl FnOnce(&mut App) + 'static) {
        let focus = cx.focus_handle();
        let go_ahead = Rc::new(Cell::new(Some(go_ahead)));
        // Only once: the question can still be clicked while it fades out.
        let answer_yes = move |window: &mut Window, cx: &mut App| {
            if let Some(go_ahead) = go_ahead.take() {
                window.close_dialog(cx);
                go_ahead(cx);
            }
        };
        window.open_alert_dialog(cx, {
            let focus = focus.clone();
            move |alert, _, cx| {
                let on_click = answer_yes.clone();
                // For Enter while the focus is on the question itself, as after a click on it.
                let on_enter = answer_yes.clone();
                alert
                    .title(self.title.clone())
                    .description(self.description.clone())
                    .on_ok(move |_, window, cx| {
                        on_enter(window, cx);
                        false
                    })
                    .footer(
                        DialogFooter::new()
                            .child(
                                div().debug_selector(|| "answer-no".into()).child(
                                    Button::new("no")
                                        .label(tr(cx, TextKey::Cancel))
                                        .on_click(|_, window, cx| window.close_dialog(cx)),
                                ),
                            )
                            .child(
                                div().debug_selector(|| "answer-yes".into()).child(
                                    Button::new("yes")
                                        .label(self.yes)
                                        .with_variant(self.yes_variant)
                                        .track_focus(&focus)
                                        .on_click(move |_, window, cx| on_click(window, cx)),
                                ),
                            ),
                    )
            }
        });
        window.focus(&focus, cx);
    }
}

#[cfg(test)]
mod tests {
    use floret_core::storage::NoteStore as _;
    use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext};

    use crate::test_app::{TestApp, bounds, click, press};
    use crate::views::note_actions::confirm_delete_note;

    /// Asks whether to delete the first of two notes. Returns whether both are there after
    /// `answer`.
    fn is_kept_after(
        answer: impl FnOnce(AnyWindowHandle, &mut TestAppContext),
        cx: &mut TestAppContext,
    ) -> bool {
        let app = TestApp::start(&["one", "two"], cx);
        let main = app.open_main(cx);
        cx.update_window(main, |_, window, cx| {
            confirm_delete_note(app.notes[0], window, cx);
        })
        .expect("the main window is open");
        cx.run_until_parked();
        answer(main, cx);
        cx.run_until_parked();

        let left = app.other_process().list().expect("list");
        assert!(left.iter().any(|note| note.id == app.notes[1]));
        left.len() == 2
    }

    #[gpui_kit::test]
    fn enter_goes_ahead(cx: &mut TestAppContext) {
        assert!(!is_kept_after(|window, cx| press(window, "enter", cx), cx));
    }

    #[gpui_kit::test]
    fn escape_does_not(cx: &mut TestAppContext) {
        assert!(is_kept_after(|window, cx| press(window, "escape", cx), cx));
    }

    #[gpui_kit::test]
    fn enter_presses_the_button_that_tab_led_to(cx: &mut TestAppContext) {
        let to_cancel_and_enter = |window, cx: &mut TestAppContext| {
            press(window, "shift-tab", cx);
            press(window, "enter", cx);
        };
        assert!(is_kept_after(to_cancel_and_enter, cx));
    }

    #[gpui_kit::test]
    fn both_buttons_answer(cx: &mut TestAppContext) {
        for (button, kept) in [("answer-no", true), ("answer-yes", false)] {
            let click_it = |window, cx: &mut TestAppContext| {
                let place = bounds(window, button, cx).expect("the button is shown");
                click(window, place.center(), cx);
            };
            assert_eq!(is_kept_after(click_it, cx), kept, "{button}");
        }
    }
}
