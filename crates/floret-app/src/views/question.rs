//! Questions that are asked before something is done, with yes or no for an answer, or
//! which of two things to do.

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

/// Does what one of the buttons stands for.
type Act = Box<dyn FnOnce(&mut Window, &mut App)>;

impl Question {
    /// Asks, and calls `go_ahead` if the answer is yes.
    pub fn ask(self, window: &mut Window, cx: &mut App, go_ahead: impl FnOnce(&mut App) + 'static) {
        let cancel = tr(cx, TextKey::Cancel);
        let go_ahead = Box::new(move |_: &mut Window, cx: &mut App| go_ahead(cx));
        self.open(cancel, Box::new(|_, _| ()), go_ahead, window, cx);
    }

    /// Asks which of two things to do: `go_ahead`, or `instead`, for which the other button
    /// is called `no`. Neither is done with Escape.
    pub fn ask_which(
        self,
        no: &'static str,
        window: &mut Window,
        cx: &mut App,
        go_ahead: impl FnOnce(&mut Window, &mut App) + 'static,
        instead: impl FnOnce(&mut Window, &mut App) + 'static,
    ) {
        self.open(no, Box::new(instead), Box::new(go_ahead), window, cx);
    }

    /// The button to go ahead has the focus, so Enter is a yes and Escape a no. Left to
    /// itself, gpui-component would focus Cancel, and not show it before Tab is pressed: with
    /// Enter the question would go away, and nothing would tell why the note is still there.
    fn open(self, no: &'static str, on_no: Act, on_yes: Act, window: &mut Window, cx: &mut App) {
        let focus = cx.focus_handle();
        // One of them, and once: the question can still be clicked while it fades out.
        let answers = Rc::new(Cell::new(Some((on_no, on_yes))));
        let answer = move |is_yes: bool, window: &mut Window, cx: &mut App| {
            if let Some((on_no, on_yes)) = answers.take() {
                window.close_dialog(cx);
                if is_yes {
                    on_yes(window, cx);
                } else {
                    on_no(window, cx);
                }
            }
        };
        window.open_alert_dialog(cx, {
            let focus = focus.clone();
            move |alert, _, _| {
                let (on_yes, on_no) = (answer.clone(), answer.clone());
                // For Enter while the focus is on the question itself, as after a click on it.
                let on_enter = answer.clone();
                alert
                    .title(self.title.clone())
                    .description(self.description.clone())
                    .on_ok(move |_, window, cx| {
                        on_enter(true, window, cx);
                        false
                    })
                    .footer(
                        DialogFooter::new()
                            .child(
                                div().debug_selector(|| "answer-no".into()).child(
                                    Button::new("no")
                                        .label(no)
                                        .on_click(move |_, window, cx| on_no(false, window, cx)),
                                ),
                            )
                            .child(
                                div().debug_selector(|| "answer-yes".into()).child(
                                    Button::new("yes")
                                        .label(self.yes)
                                        .with_variant(self.yes_variant)
                                        .track_focus(&focus)
                                        .on_click(move |_, window, cx| on_yes(true, window, cx)),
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
    use crate::views::note_actions::confirm_delete_notes;

    /// Asks whether to delete the first of two notes. Returns whether both are there after
    /// `answer`.
    fn is_kept_after(
        answer: impl FnOnce(AnyWindowHandle, &mut TestAppContext),
        cx: &mut TestAppContext,
    ) -> bool {
        let app = TestApp::start(&["one", "two"], cx);
        let main = app.open_main(cx);
        cx.update_window(main, |_, window, cx| {
            confirm_delete_notes(vec![app.notes[0]], window, cx);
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
