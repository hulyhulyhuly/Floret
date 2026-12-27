//! A dialog that asks for a line of text, such as the name of a category.

use std::rc::Rc;

use floret_core::Result;
use floret_core::i18n::TextKey;
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, v_flex};
use gpui_kit::{
    App, AppContext as _, InteractiveElement as _, ParentElement as _, SharedString, Styled as _,
    Window, div,
};

use crate::state::FloretAppGlobal;
use crate::text::tr;

/// What the dialog says.
pub(crate) struct TextPrompt {
    pub title: SharedString,
    pub placeholder: &'static str,
    /// What the button is called that takes the text.
    pub ok: &'static str,
    pub initial: String,
    /// Whether no text is an answer as well.
    pub may_be_blank: bool,
}

impl TextPrompt {
    /// Asks, and hands the text to `submit`. If that fails, the dialog stays and tells why.
    ///
    /// It opens once the current event is handled. By then the menu that led here
    /// has closed and given the focus back, usually to the editor, and that is
    /// where the dialog returns it. Opened at once, the dialog would return it to
    /// the menu, which no longer exists.
    pub fn ask(
        self,
        window: &mut Window,
        cx: &mut App,
        submit: impl Fn(&str, &mut App) -> Result<()> + 'static,
    ) {
        window
            .spawn(cx, async move |cx| {
                cx.update(|window, cx| self.open(window, cx, submit)).ok();
            })
            .detach();
    }

    fn open(
        self,
        window: &mut Window,
        cx: &mut App,
        submit: impl Fn(&str, &mut App) -> Result<()> + 'static,
    ) {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(self.placeholder)
                .default_value(self.initial)
        });
        // What is wrong with the text, until it is another one.
        let problem = cx.new(|_| None::<SharedString>);
        cx.subscribe(&input, {
            let problem = problem.downgrade();
            move |_, event, cx| {
                if matches!(event, InputEvent::Change) {
                    problem
                        .update(cx, |problem, cx| {
                            *problem = None;
                            cx.notify();
                        })
                        .ok();
                }
            }
        })
        .detach();

        let submit = Rc::new(submit);
        window.open_alert_dialog(cx, {
            let input = input.clone();
            move |alert, _, cx| {
                let (input, submit) = (input.clone(), Rc::clone(&submit));
                let message = problem.read(cx).clone().map(|message| {
                    div()
                        .debug_selector(|| "prompt-problem".into())
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(message)
                });
                let field = v_flex().gap_2().child(Input::new(&input)).children(message);
                let problem = problem.clone();
                alert
                    .title(self.title.clone())
                    .child(field)
                    .confirm()
                    .button_props(
                        DialogButtonProps::default()
                            .ok_text(self.ok)
                            .cancel_text(tr(cx, TextKey::Cancel)),
                    )
                    .on_ok(move |_, window, cx| {
                        let text = input.read(cx).value();
                        if !self.may_be_blank && text.trim().is_empty() {
                            return false;
                        }
                        match submit(&text, cx) {
                            // Gives the focus back at once. If `true` closed the
                            // dialog, that would wait until it has faded out, and
                            // whatever is typed until then would be lost.
                            Ok(()) => window.close_dialog(cx),
                            Err(error) => {
                                let state = FloretAppGlobal::state(cx);
                                let message = state.read(cx).explain(&error);
                                problem.update(cx, |problem, cx| {
                                    *problem = Some(message.into());
                                    cx.notify();
                                });
                                window.refresh();
                            }
                        }
                        false
                    })
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, TestAppContext};

    use crate::test_app::{TestApp, bounds, press};
    use crate::views::note_actions::prompt_new_category;

    #[gpui_kit::test]
    fn what_is_wrong_with_a_name_stands_below_it(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = app.open_main(cx);
        app.state.update(cx, |state, cx| {
            state.create_category("Work", cx).expect("a category");
        });
        cx.update_window(window, |_, window, cx| prompt_new_category(window, cx))
            .expect("the window is open");
        cx.run_until_parked();
        let is_told = |cx: &mut TestAppContext| bounds(window, "prompt-problem", cx).is_some();
        let categories =
            |cx: &TestAppContext| app.state.read_with(cx, |state, _| state.categories().len());
        cx.simulate_input(window, "Work");
        assert!(!is_told(cx));
        press(window, "enter", cx);
        cx.run_until_parked();
        assert!(is_told(cx));

        cx.simulate_input(window, " 2");
        cx.run_until_parked();
        assert!(!is_told(cx), "that is another name");
        assert_eq!(categories(cx), 1);
        press(window, "enter", cx);
        cx.run_until_parked();
        assert_eq!(categories(cx), 2);
    }
}
